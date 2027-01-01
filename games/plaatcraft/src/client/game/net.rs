/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The integrated server, the LAN connections and the responses of the server.

use super::Game;
use crate::client::local::Local;
use crate::client::network;
use crate::client::platform::{Address, Platform};
use crate::menu::Page;
use crate::protocol::{GAME_PORT, Request, Response, ServerFrame};
use crate::server::{Outgoing, Server};
use crate::world::{self, ChunkData, Coord};

impl<P: Platform> Game<P> {
    // Runs the integrated server with the world and delivers what it sends.
    pub(super) fn serve(&mut self, run: impl FnOnce(&mut Server, &mut Local<'_, P>)) {
        let Some(server) = &mut self.server else {
            return;
        };
        let mut world = Local {
            stream: &mut self.stream,
            saved: &mut self.saved,
            storage: &self.storage,
        };
        run(server, &mut world);
        for outgoing in server.outgoing() {
            self.deliver(outgoing);
        }
    }

    fn deliver(&mut self, outgoing: Outgoing) {
        match outgoing {
            Outgoing::To(id, response) => {
                if self.player.id == id {
                    self.response(response);
                } else if let Some(index) = self.locals.iter().position(|player| player.id == id) {
                    self.as_local(index, |game| game.response(response));
                } else {
                    self.network.respond(id, ServerFrame::Response(response));
                }
            }
            Outgoing::All(response) => {
                if self.hosting {
                    self.network.broadcast(response.clone());
                }
                self.response(response);
            }
            Outgoing::Terrain(id, coord) => self.queue_job(id, coord, None),
            Outgoing::Blocks(id, coord, tag) => self.queue_job(id, coord, Some(tag)),
            Outgoing::CancelTerrain(id) => {
                self.jobs
                    .retain(|&(peer, _, tag)| peer != id || tag.is_some());
                self.stream.cancel_jobs(id);
            }
            Outgoing::Log(message) => self.tell(message),
        }
    }

    // Queues the terrain of a guest, a full queue answers without the chunk.
    fn queue_job(&mut self, id: u32, coord: Coord, tag: Option<u64>) {
        if self.jobs.len() < 256 {
            self.jobs.push_back((id, coord, tag));
            return;
        }
        self.network.respond(id, chunk_frame(coord, tag, 0, None));
    }

    // Sends a request to the server of the played world, here or on the LAN.
    pub(super) fn send(&mut self, request: Request) {
        let id = self.player.id;
        if self.stream.remote {
            self.network.request(request);
        } else {
            self.serve(|server, world| server.request(world, id, request));
        }
    }

    pub(super) fn join(&mut self, address: Address) {
        self.close_network();
        self.joining = Some(self.seconds());
        self.network.connect(address, &self.settings.username);
        self.tell("Connecting...");
        if self.page() != Some(Page::Multiplayer) {
            self.show(Some(Page::Multiplayer));
        }
    }

    pub(super) fn network_events(&mut self, now: f32) {
        for event in self.network.events() {
            match event {
                network::Event::Status(message) => self.tell(message),
                // The world can be left before it opened
                network::Event::Hosted if self.server.is_some() => {
                    self.hosting = true;
                    // The local player count may have changed while networking started.
                    self.network.local_players(self.locals.len() + 1);
                    self.tell(format!(
                        "World opened to LAN (up to {} guests)",
                        P::MAX_GUESTS.saturating_sub(self.locals.len())
                    ));
                }
                network::Event::Found(address, announcement) => {
                    if let Some(found) = self
                        .found
                        .iter_mut()
                        .find(|(found, _, _)| *found == address)
                    {
                        *found = (address, announcement, now);
                    } else if self.found.len() < 16 {
                        self.found.push((address, announcement, now));
                    }
                }
                // Guests play with the id of their connection, their datagrams use it
                network::Event::Joined(id, name)
                    if self.hosting && id >= P::MAX_LOCAL_PLAYERS as u32 =>
                {
                    let mut joined = Err(String::new());
                    self.serve(|server, world| {
                        joined = if server.players() > P::MAX_GUESTS {
                            Err("World is full".into())
                        } else {
                            server.join(world, Some(id), &name)
                        }
                    });
                    let frame = match joined {
                        Ok(welcome) => ServerFrame::Accepted {
                            welcome,
                            token: crate::random() ^ u64::from(id),
                            udp_port: GAME_PORT,
                        },
                        Err(error) => ServerFrame::Rejected(error),
                    };
                    self.network.respond(id, frame);
                }
                network::Event::Request(id, request)
                    if self.hosting && id >= P::MAX_LOCAL_PLAYERS as u32 =>
                {
                    self.serve(|server, world| server.request(world, id, request));
                }
                // The connection to a LAN world has id 0, which is the host's id for the server
                network::Event::Left(0) => {
                    if self.stream.remote || self.joining.is_some() {
                        self.disconnected("Disconnected from the server");
                    }
                }
                network::Event::Left(id) if id >= P::MAX_LOCAL_PLAYERS as u32 => {
                    self.serve(|server, world| server.leave(world, id))
                }
                network::Event::Server(frame) => self.server_frame(*frame),
                _ => {}
            }
        }
        self.found.retain(|(_, _, seen)| now - *seen < 5.0);
        let rows = self.server_rows();
        if let Some(menu) = &mut self.player.menu
            && menu.page == Page::Multiplayer
        {
            let selected = menu.selected;
            menu.set_rows(rows, selected);
        }
        if self.joining.is_some_and(|started| now - started > 20.0) {
            self.joining = None;
            self.network.stop();
            self.tell("Connection timed out");
        }
    }

    fn server_frame(&mut self, frame: ServerFrame) {
        match frame {
            ServerFrame::Accepted { welcome, .. } if self.joining.is_some() => {
                self.joining = None;
                self.active = false;
                self.server = None;
                self.stream.reset(world::WORLD_SEED);
                self.stream.remote = true;
                self.enter(&welcome);
                self.tell("Connected");
            }
            ServerFrame::Rejected(message) => {
                self.joining = None;
                self.tell(message);
                self.network.stop();
            }
            ServerFrame::Response(response) if self.stream.remote => self.response(response),
            _ => {}
        }
    }

    // Handles a response of the server, of this console's world or of a LAN world.
    fn response(&mut self, response: Response) {
        match response {
            Response::Terrain {
                coord,
                revision,
                chunk,
            } => self.stream.receive(coord, revision, chunk),
            // The integrated server changed the stream itself already
            Response::Edited {
                edits,
                revision: Some(revision),
                by,
            } if self.stream.remote && revision > self.remote_revision => {
                for edit in &edits {
                    // The player's own breaks burst when it breaks them
                    if by != self.player.id
                        && edit.material == 0
                        && let Some(material) = self.stream.block(edit.position)
                    {
                        self.particles.burst(edit.position, material);
                    }
                }
                self.remote_revision = revision;
                self.stream.invalidate(&edits, revision);
            }
            Response::State {
                sequence,
                body,
                others,
            } => {
                let flying = self.player.camera.flying;
                let stream = &mut self.stream;
                self.player
                    .prediction
                    .reconcile(sequence, body, &mut self.player.camera, |p| stream.block(p));
                if self.player.camera.flying != flying {
                    self.sounds.fly(self.player.camera.flying);
                }
                self.player.players = others;
            }
            Response::Time { night } => self.night = night,
            Response::Chat { name, text } => self.tell(format!("{name}: {text}")),
            Response::Message(message) => self.tell(message),
            Response::Disconnected(message) if self.stream.remote => self.disconnected(message),
            _ => {}
        }
    }

    // Leaves the LAN world and looks for worlds again.
    fn disconnected(&mut self, message: impl Into<String>) {
        self.leave_world();
        self.network.discover();
        self.show(Some(Page::Multiplayer));
        self.tell(message);
    }

    pub(super) fn network_tick(&mut self) {
        if self.stream.remote {
            for coord in self.stream.requests() {
                self.network.request(Request::Terrain(coord));
            }
            return;
        }
        // The stream keeps the chunks around the guests too
        self.stream.centers = self.server.as_ref().map_or_else(Vec::new, Server::centers);
        while let Some(&(id, coord, tag)) = self.jobs.front() {
            if !self.stream.job(id, coord, tag) {
                break;
            }
            self.jobs.pop_front();
        }
        for result in self.stream.results() {
            let frame = chunk_frame(
                result.coord,
                result.tag,
                result.revision,
                Some(result.chunk),
            );
            self.network.respond(result.id, frame);
        }
    }
}

// The answer to a guest's terrain request, or its blocks request when it has a tag.
const fn chunk_frame(
    coord: Coord,
    tag: Option<u64>,
    revision: u64,
    chunk: Option<ChunkData>,
) -> ServerFrame {
    ServerFrame::Response(match tag {
        Some(tag) => Response::Blocks { coord, tag, chunk },
        None => Response::Terrain {
            coord,
            revision,
            chunk,
        },
    })
}

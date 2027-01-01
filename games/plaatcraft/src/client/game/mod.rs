/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The game loop of the consoles: the title screen over the turning default world, the
//! menus, playing a world of the SD card in the integrated server or a LAN world, and the
//! inventory's block grid.

mod draw;
mod menus;
mod net;
mod play;

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::mem;

pub use draw::viewport;
use play::Repeat;

use super::input::{Button, Context, Pad};
use super::local::{Local, Saved};
use super::network::Network;
use super::platform::{Address, Controller, Gpu, Platform};
use super::render::Renderer;
use super::settings::Settings;
use super::sound::Sounds;
use super::storage::{Opened, Storage, WorldFile};
use super::stream::Stream;
use crate::avatars::Others;
use crate::camera::Camera;
use crate::hotbar::Hotbar;
use crate::menu::{self, Menu, Page};
use crate::particles::Particles;
use crate::prediction::Prediction;
use crate::protocol::{Announcement, GAME_PORT, PlayerInfo, Welcome};
use crate::raycast::Hit;
use crate::server::{HOST, Server, TICK};
use crate::sound::Footsteps;
use crate::world::{self, Coord};

// The chat shows the last few messages for a while, like the desktop chat.
const CHAT_RECENT: usize = 5;
// How long the held block swings when the player breaks or places a block, like the desktop.
const SWING_DURATION: f32 = 0.3;
// The title screen background turns around the default world, like the desktop game.
const BACKGROUND_TURN_SPEED: f32 = 0.05;
// Saves write to the slow SD card in the background, only the changed chunks with synced
// journal writes. The game autosaves every two minutes, when the pause menu opens and when
// the world closes, so a power loss loses little and the card isn't written all the time.
const AUTOSAVE_INTERVAL: f32 = 120.0;

// The inventory grid.
const CELL: f32 = 44.0;
const COLUMNS: usize = 9;
const INVENTORY_TOP: f32 = 84.0;
const ROWS: usize = 6;
const INVENTORY_PAGE: usize = COLUMNS * ROWS;

/// The first block of the inventory page with the focused block.
const fn page_start(focus: usize) -> usize {
    focus / INVENTORY_PAGE * INVENTORY_PAGE
}

#[derive(Clone, Copy, Default)]
struct MenuPointer {
    position: Option<[f32; 2]>,
    pointing: bool,
}

impl MenuPointer {
    fn moved(&mut self, pointer: Option<[f32; 3]>) -> Option<[f32; 2]> {
        let Some([x, y, _]) = pointer else {
            self.position = None;
            return None;
        };
        if !x.is_finite()
            || !y.is_finite()
            || self
                .position
                .is_some_and(|[px, py]| (x - px).abs() < 2.0 && (y - py).abs() < 2.0)
        {
            return None;
        }
        self.position = Some([x, y]);
        self.pointing = true;
        self.position
    }
}

// The independent controls and prediction of one local player.
struct LocalPlayer {
    menu: Option<Menu>,
    inventory: bool,
    focus: usize,
    menu_pointer: MenuPointer,
    camera: Camera,
    hotbar: Hotbar,
    target: Option<Hit>,
    pad: Pad,
    breaking: Repeat,
    placing: Repeat,
    last_jump: Option<f32>,
    name_shown: Option<(u8, f32)>,
    swing: f32,
    prediction: Prediction,
    id: u32,
    players: Vec<PlayerInfo>,
    others: Others,
    footsteps: Footsteps,
}

/// The game of a console, its port runs it with [`Game::run`].
pub struct Game<P: Platform> {
    player: LocalPlayer,
    locals: Vec<LocalPlayer>,
    player_index: usize,
    menu_pointers: Vec<MenuPointer>,
    gpu: P::Gpu,
    controller: P::Controller,
    renderer: Renderer,
    stream: Stream<P>,
    night: bool,
    exit: bool,
    sounds: Sounds<P::Audio>,
    // The system's clock can be far from zero, which an f32 can't hold precisely, so time
    // starts here
    started: f64,
    last_frame: f32,
    frames: u32,
    fps: u32,
    last_fps: f32,
    settings: Settings,
    storage: Storage<P>,
    worlds: Vec<WorldFile>,
    // Whether a world of this console is played, the next field is its name
    active: bool,
    world_name: String,
    last_save: f32,
    messages: VecDeque<(String, f32)>,
    particles: Particles,
    network: Network,
    // The integrated server of a world played on this console, and what it saves
    server: Option<Server>,
    saved: Saved,
    // The terrain the guests asked for, which the stream's worker builds in turn
    jobs: VecDeque<(u32, Coord, Option<u64>)>,
    hosting: bool,
    joining: Option<f32>,
    found: Vec<(Address, Announcement, f32)>,
    state_elapsed: f32,
    remote_revision: u64,
}

impl LocalPlayer {
    fn new() -> Self {
        Self {
            menu: None,
            inventory: false,
            focus: 0,
            menu_pointer: MenuPointer::default(),
            camera: background_camera(),
            hotbar: Hotbar::default(),
            target: None,
            pad: Pad::default(),
            breaking: Repeat::default(),
            placing: Repeat::default(),
            last_jump: None,
            name_shown: None,
            swing: 0.0,
            prediction: Prediction::default(),
            id: HOST,
            players: Vec::new(),
            others: Others::default(),
            footsteps: Footsteps::default(),
        }
    }

    fn moved_menu_pointer(&mut self) -> Option<[f32; 2]> {
        self.menu_pointer.moved(self.pad.pointer)
    }

    /// Plays as the welcomed player, at its saved position with its hotbar.
    fn enter(&mut self, welcome: &Welcome, auto_jump: bool) {
        self.camera = Camera::default();
        welcome.player.restore(&mut self.camera);
        self.camera.auto_jump = auto_jump;
        self.hotbar = welcome.player.hotbar;
        self.prediction = Prediction::new(&self.camera);
        self.id = welcome.id;
    }
}

impl<P: Platform> Game<P> {
    /// Starts the game on the title screen, with the settings of the SD card.
    pub fn new(gpu: P::Gpu, audio: P::Audio, controller: P::Controller) -> Self {
        let renderer = Renderer::new(gpu.size(), P::RENDER_DISTANCE);
        let storage = Storage::new();
        let sqlite = storage.sqlite.clone();
        let worlds = storage.worlds();
        let settings = storage.load_settings().unwrap_or_else(Settings::new::<P>);
        let mut sounds = Sounds::new(audio);
        sounds.set_volume(settings.game.volume);
        let mut menu = Menu::default();
        menu.remotes = P::REMOTE_MANAGEMENT;
        let mut player = LocalPlayer::new();
        player.menu = Some(menu);
        Self {
            player_index: 0,
            menu_pointers: (0..=P::MAX_LOCAL_PLAYERS)
                .map(|_| MenuPointer::default())
                .collect(),
            player,
            locals: Vec::new(),
            gpu,
            controller,
            renderer,
            storage,
            worlds,
            stream: Stream::start(sqlite),
            night: false,
            exit: false,
            sounds,
            started: P::seconds(),
            last_frame: 0.0,
            frames: 0,
            fps: 0,
            last_fps: 0.0,
            settings,
            active: false,
            world_name: String::new(),
            last_save: 0.0,
            messages: VecDeque::new(),
            particles: Particles::default(),
            network: Network::new::<P>(),
            server: None,
            saved: Saved::default(),
            jobs: VecDeque::new(),
            hosting: false,
            joining: None,
            found: Vec::new(),
            state_elapsed: 0.0,
            remote_revision: 0,
        }
    }

    fn screen_players(&self) -> usize {
        if self.gpu.primary_screen_size().is_some() && !self.locals.is_empty() {
            self.locals.len()
        } else {
            self.locals.len() + 1
        }
    }

    fn view_size(&self) -> [f32; 2] {
        let [width, height] = self.gpu.size();
        let [_, _, w, h] = viewport(self.screen_players(), 0);
        [width * w / h, height]
    }

    fn control_size(&self) -> [f32; 2] {
        if self.player_index == 0
            && let Some(size) = self.gpu.primary_screen_size()
        {
            return size;
        }
        if self.global_menu() {
            return self.gpu.size();
        }
        self.view_size()
    }

    fn global_menu(&self) -> bool {
        self.player
            .menu
            .as_ref()
            .is_some_and(|menu| !matches!(menu.page, Page::Tools | Page::Chat))
    }

    fn map_pointer(&mut self, index: usize) {
        if self.global_menu() || (index == 0 && self.gpu.primary_screen_size().is_some()) {
            return;
        }
        let [_, _, w, h] = viewport(self.screen_players(), 0);
        if let Some(pointer) = &mut self.player.pad.pointer {
            // Each controller points at its own view using the whole sensor bar or touch screen.
            pointer[0] = pointer[0] * w / h;
        }
    }

    fn set_local_players(&mut self, count: usize) {
        if !self.active || self.player.id != HOST || !(1..=P::MAX_LOCAL_PLAYERS).contains(&count) {
            return;
        }
        let Some(server) = &self.server else {
            return;
        };
        let additional = count.saturating_sub(self.locals.len() + 1);
        if server.players() + additional > P::MAX_GUESTS + 1 {
            self.tell("World is full - disconnect online players first");
            return;
        }
        while self.locals.len() + 1 > count {
            let player = self.locals.pop().expect("Local player");
            self.serve(|server, world| server.leave(world, player.id));
        }
        while self.locals.len() + 1 < count {
            let slot = self.locals.len() + 2;
            // Stable names preserve each local slot's position and hotbar across sessions.
            let name = format!("Local Player {slot}");
            let mut joined = None;
            self.serve(|server, world| {
                joined = Some(server.join(world, Some((slot - 1) as u32), &name))
            });
            match joined {
                Some(Ok(welcome)) => {
                    let mut player = LocalPlayer::new();
                    player.enter(&welcome, self.settings.game.auto_jump);
                    self.locals.push(player);
                }
                Some(Err(error)) => {
                    self.tell(error);
                    break;
                }
                None => break,
            }
        }
        self.controller.local_players(self.locals.len() + 1);
        if self.hosting {
            self.network.local_players(self.locals.len() + 1);
        }
        self.show(Some(Page::Pause));
        self.save();
    }

    fn seconds(&self) -> f32 {
        (P::seconds() - self.started) as f32
    }

    fn tell(&mut self, text: impl Into<String>) {
        if self.messages.len() == CHAT_RECENT {
            self.messages.pop_front();
        }
        let now = self.seconds();
        self.messages.push_back((text.into(), now));
    }

    const fn playing(&self) -> bool {
        self.active || self.stream.remote
    }
    fn session(&self) -> menu::Session {
        if self.stream.remote {
            menu::Session::Guest
        } else if self.active {
            menu::Session::Host {
                lan: self.hosting.then_some(GAME_PORT),
            }
        } else {
            menu::Session::None
        }
    }
    // Closes the world and shows the turning default world again.
    fn leave_world(&mut self) {
        self.serve(|server, world| server.stop(world));
        if self.active {
            self.stream.save(self.saved.clone());
            if let Err(error) = self.stream.flush() {
                self.tell(error);
            }
            self.storage.close();
        }
        self.server = None;
        self.locals.clear();
        self.player_index = 0;
        self.controller.local_players(1);
        self.close_network();
        self.active = false;
        self.stream.reset(world::WORLD_SEED);
        self.particles.particles.clear();
        self.player.target = None;
        self.player.camera = background_camera();
        self.night = false;
    }
    fn close_network(&mut self) {
        self.network.stop();
        self.hosting = false;
        self.joining = None;
        self.jobs.clear();
        self.player.players.clear();
    }
    // Saves the world of this console in the background, the server of a LAN world saves
    // itself.
    fn save(&mut self) {
        if self.active {
            self.serve(|server, world| server.save_all(world));
            self.stream.save(self.saved.clone());
            self.last_save = self.seconds();
        }
    }

    // Saves the world of this console and waits until it's on the card.
    fn flush(&mut self) -> bool {
        self.save();
        match self.stream.flush() {
            Ok(()) => true,
            Err(error) => {
                self.tell(error);
                false
            }
        }
    }

    fn open(&mut self, name: &str) {
        match self.storage.open(name) {
            Ok(opened) => {
                self.world_name = name.into();
                self.start(opened);
            }
            Err(error) => self.tell(error),
        }
    }

    fn create(&mut self, name: &str) -> Result<(), String> {
        let name = self.storage.create(name, crate::random())?;
        self.open(&name);
        Ok(())
    }

    // Plays an opened world of this console in its integrated server and joins it as the host.
    fn start(&mut self, opened: Opened) {
        self.close_network();
        self.stream.reset(opened.seed);
        self.saved = opened.saved;
        let mut world = Local {
            stream: &mut self.stream,
            saved: &mut self.saved,
            storage: &self.storage,
        };
        let fluids = world.saved.fluids.clone();
        let mut server = Server::new(&mut world, P::LIMITS, &fluids);
        let joined = server.join(&mut world, Some(HOST), &self.settings.username);
        match joined {
            Ok(welcome) => {
                self.server = Some(server);
                self.active = true;
                self.last_save = self.seconds();
                self.enter(&welcome);
            }
            Err(error) => {
                self.storage.close();
                self.tell(error);
            }
        }
    }

    // Starts playing as the welcomed player, of this console's world or of a LAN world.
    fn enter(&mut self, welcome: &Welcome) {
        self.player.enter(welcome, self.settings.game.auto_jump);
        self.night = welcome.player.night;
        self.remote_revision = welcome.revision;
        self.particles.particles.clear();
        self.player.target = None;
        self.player.last_jump = None;
        self.player.footsteps = Footsteps::default();
        self.player.players.clear();
        self.show(None);
    }

    const fn context(&self) -> Context {
        if self.player.inventory {
            Context::Inventory
        } else if self.player.menu.is_some() {
            Context::Menu
        } else {
            Context::Play
        }
    }

    /// Plays until the player quits or the console stops the game, then saves the world.
    /// Returns true when the player chose Quit, false when the console requested an exit.
    pub fn run(&mut self) -> bool {
        while !self.exit && P::running() {
            let now = self.seconds();
            let dt = (now - self.last_frame).min(0.1);
            self.last_frame = now;
            self.controller.poll();
            self.player.pad = self
                .controller
                .desktop(self.context())
                .merge(self.controller.read_player(0, self.context()));
            self.map_pointer(0);
            self.network_events(now);
            self.update_controls(dt, now);
            self.stream.set_views(
                self.locals
                    .iter()
                    .map(|player| player.camera.chunk())
                    .collect(),
            );
            self.stream.update(self.player.camera.chunk());
            if !self.playing() {
                self.player.camera.yaw =
                    (self.player.camera.yaw + dt * BACKGROUND_TURN_SPEED) % TAU;
            } else {
                self.tick_player(dt);
                self.particles.update(dt, |p| self.stream.block(p));
                self.state_elapsed += dt;
                while self.state_elapsed >= TICK {
                    self.state_elapsed -= TICK;
                    self.serve(|server, world| server.tick(world));
                }
                self.network_tick();
                if now - self.last_save >= AUTOSAVE_INTERVAL {
                    self.save();
                }
                if let Some(error) = self.stream.error() {
                    self.tell(error);
                }
            }
            self.draw_frame(now, dt);
            self.frames += 1;
            if now - self.last_fps >= 1.0 {
                self.fps = (self.frames as f32 / (now - self.last_fps) + 0.5) as u32;
                self.frames = 0;
                self.last_fps = now;
            }
        }
        self.leave_world();
        self.exit
    }

    fn update_controls(&mut self, dt: f32, now: f32) {
        let shared_menu = self.global_menu();
        let pause = !shared_menu
            && self.playing()
            && (self.locals.len() + 1..P::MAX_LOCAL_PLAYERS).any(|index| {
                self.controller
                    .read_player(index, Context::Play)
                    .pressed(Button::Pause)
            });
        if pause {
            self.show(Some(Page::Pause));
            self.save();
        } else if shared_menu {
            self.update_shared_menu(dt, now);
        } else {
            self.update_player(dt, now);
        }
        self.update_local_players(dt, now, shared_menu || pause);
    }

    fn update_shared_menu(&mut self, dt: f32, now: f32) {
        let size = self.control_size();
        let mut selected: Option<(usize, Pad, bool)> = None;
        // Button presses take priority over pointer movement from another controller.
        for index in 0..=P::MAX_LOCAL_PLAYERS {
            let mut pad = if index == P::MAX_LOCAL_PLAYERS {
                self.controller.desktop(Context::Menu)
            } else {
                self.controller.read_player(index, Context::Menu)
            };
            let source = if index == 0 || index == P::MAX_LOCAL_PLAYERS {
                self.gpu.primary_screen_size().unwrap_or(self.gpu.size())
            } else {
                self.gpu.size()
            };
            if let Some(pointer) = &mut pad.pointer {
                pointer[0] *= size[0] / source[0];
                pointer[1] *= size[1] / source[1];
            }
            let moved = self.menu_pointers[index].moved(pad.pointer).is_some();
            if (pad.has_action() || moved)
                && selected
                    .is_none_or(|(_, previous, _)| pad.has_action() && !previous.has_action())
            {
                selected = Some((index, pad, moved));
            }
        }
        let primary_pad = self.player.pad;
        let primary_pointer = self.player.menu_pointer;
        self.player.pad = Pad::default();
        if let Some((index, mut pad, moved)) = selected {
            let pointer = self.menu_pointers[index];
            self.player.menu_pointer = pointer;
            if pointer.pointing && (moved || pad.pressed(Button::Select)) {
                self.player.menu_pointer.position = None;
            } else {
                pad.pointer = None;
            }
            self.player.pad = pad;
            let page = self.page();
            self.update_player(dt, now);
            self.menu_pointers[index].pointing = self.player.menu_pointer.pointing;
            if self.page() != page {
                self.menu_pointers[index].position = None;
            }
        } else {
            self.update_player(dt, now);
        }
        self.player.pad = primary_pad;
        self.player.menu_pointer = primary_pointer;
    }

    fn update_local_players(&mut self, dt: f32, now: f32, shared_menu: bool) {
        for index in 0..self.locals.len() {
            let pad = self.controller.read_player(index + 1, Context::Play);
            if !shared_menu
                && !self.global_menu()
                && !self.locals[index]
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.page.typing())
                && pad.pressed(Button::Pause)
            {
                self.show(Some(Page::Pause));
                self.save();
            }
            let paused = shared_menu || self.global_menu();
            self.as_local(index, |game| {
                if paused {
                    game.player.pad = Pad::default();
                } else {
                    game.player.pad = game.controller.read_player(index + 1, game.context());
                    game.map_pointer(index + 1);
                    game.update_player(dt, now);
                }
                game.tick_player(dt);
            });
        }
    }

    /// Runs with the local player of the index as the current player.
    pub(super) fn as_local(&mut self, index: usize, run: impl FnOnce(&mut Self)) {
        mem::swap(&mut self.player, &mut self.locals[index]);
        self.player_index = index + 1;
        run(self);
        mem::swap(&mut self.player, &mut self.locals[index]);
        self.player_index = 0;
    }

    fn update_player(&mut self, dt: f32, now: f32) {
        if self.playing()
            && !self.page().is_some_and(Page::typing)
            && self.player.pad.pressed(Button::Pause)
        {
            if self.page() == Some(Page::Settings) {
                self.save_settings();
            }
            if self.global_menu() {
                self.show(None);
            } else {
                self.show(Some(Page::Pause));
                self.save();
            }
            return;
        }
        if self.player.inventory {
            self.inventory();
        } else if self.player.menu.is_some() {
            self.menu();
        } else if self.playing() {
            self.play(dt, now);
        } else {
            self.show(Some(Page::Title));
        }
    }
}

// Looks over the default world from above its spawn, like the desktop title screen.
fn background_camera() -> Camera {
    Camera {
        pitch: -0.2,
        ..Camera::default()
    }
}

// MARK: Tests
#[cfg(test)]
pub(crate) mod tests;

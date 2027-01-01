/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::super::platform::{
    Audio, Fog, Io, Mtx, Mtx44, Pass, Socket, State, Texture, Thread, Vertex,
};
use super::draw::CHAT_TIME;
use super::*;
use crate::camera::Input;
use crate::client::network;
use crate::menu::{Action, Layout, Row};
use crate::protocol::{Player, Request};
use crate::sound::Effect;

// No worker or network threads: tests drive the integrated server themselves.
const LOCAL_PLAYERS: usize = 4;
pub(crate) type TestPlatform = TestConsole<4>;
pub(crate) struct TestConsole<const PLAYERS: usize>;
#[derive(Default)]
pub(crate) struct Device {
    viewports: Vec<[f32; 4]>,
    projections: Vec<[f32; 2]>,
    pads: [super::super::input::Wiimote; 5],
    draws: Vec<Draw>,
    primary_size: Option<[f32; 2]>,
    primary_screen: bool,
    desktop: Option<super::super::desktop::Desktop>,
}
struct Draw {
    primary_screen: bool,
    viewport: [f32; 4],
    size: [f32; 2],
    texture: Texture,
    vertices: Vec<Vertex>,
}

impl Socket for Device {
    fn tcp() -> Option<Self> {
        None
    }
    fn udp() -> Option<Self> {
        None
    }
    fn bind(&self, _: u16) -> bool {
        false
    }
    fn listen(&self, _: usize) -> bool {
        false
    }
    fn nonblocking(&self) {}
    fn broadcast(&self) {}
    fn connect(&self, _: Address) -> bool {
        false
    }
    fn accept(&self) -> Option<Self> {
        None
    }
    fn send(&self, _: &[u8]) -> Io {
        Io::Failed
    }
    fn receive(&self, _: &mut [u8]) -> Io {
        Io::Wait
    }
    fn send_to(&self, _: &[u8], _: Address) {}
    fn receive_from(&self, _: &mut [u8]) -> Option<(usize, Address)> {
        None
    }
}
impl Gpu for Device {
    type Mesh = ();
    fn mesh(_: &super::super::mesh::Mesh) {}
    fn has_alpha(_: usize) -> bool {
        false
    }
    fn draws(_: &(), _: usize, _: Pass) -> bool {
        false
    }
    fn size(&self) -> [f32; 2] {
        [640.0, 480.0]
    }
    fn primary_screen_size(&self) -> Option<[f32; 2]> {
        self.primary_size
    }
    fn begin_primary_screen(&mut self) {
        self.primary_screen = true;
    }
    fn begin(&mut self, _: [u8; 3], _: f32, _: f32) {
        self.primary_screen = false;
    }
    fn viewport(&mut self, rect: [f32; 4]) {
        self.viewports.push(rect);
    }
    fn projection(&mut self, matrix: &Mtx44, orthographic: bool) {
        if orthographic {
            self.projections
                .push([2.0 / matrix[0][0], -2.0 / matrix[1][1]]);
        }
    }
    fn model_view(&mut self, _: &Mtx) {}
    fn state(&mut self, _: State) {}
    fn fog(&mut self, _: Option<Fog>) {}
    fn quads(&mut self, texture: Texture, vertices: &[Vertex]) {
        self.draws.push(Draw {
            primary_screen: self.primary_screen,
            viewport: *self.viewports.last().unwrap(),
            size: *self.projections.last().unwrap(),
            texture,
            vertices: vertices.to_vec(),
        });
    }
    fn lines(&mut self, _: &[Vertex]) {}
    fn chunk(&mut self, _: &(), _: usize, _: Pass) {}
    fn present(&mut self) {}
}
impl Audio for Device {
    fn play(&mut self, _: Effect, _: [f32; 2], _: f32) {}
}
impl Controller for Device {
    fn poll(&mut self) {}
    fn read_player(&self, player: usize, context: Context) -> Pad {
        self.pads[player].pad(context)
    }
    fn desktop(&self, context: Context) -> Pad {
        self.desktop
            .as_ref()
            .map_or_else(Pad::default, |desktop| desktop.pad(context))
    }
    fn text(&self) -> &str {
        self.desktop.as_ref().map_or("", |desktop| desktop.text())
    }
    fn mouse_pointer(&self) -> Option<[f32; 2]> {
        self.desktop.as_ref().and_then(|desktop| desktop.pointer())
    }
}
impl<const PLAYERS: usize> Platform for TestConsole<PLAYERS> {
    type Socket = Device;
    type Gpu = Device;
    type Audio = Device;
    type Controller = Device;
    const NAME: &'static str = "Test";
    const MENU: menu::Platform = menu::Platform {
        keyboard: menu::Keyboard::OnScreen,
        quits: true,
        distance: false,
        confirm: "+",
        open: "Press A",
        controls: &[],
    };
    const LIMITS: crate::server::Limits = crate::server::Limits {
        fluid_radius: 0,
        fluid_updates: 0,
    };
    const RENDER_DISTANCE: i64 = 8;
    const MAX_GUESTS: usize = if PLAYERS > 4 { 7 } else { 3 };
    const MAX_LOCAL_PLAYERS: usize = PLAYERS;
    const INVENTORY_HELP: &'static str = "";
    fn spawn(_: Thread, _: Box<dyn FnOnce() + Send>) {}
    fn seconds() -> f64 {
        0.0
    }
    fn idle() {}
    fn connect_network() -> Result<[u8; 4], i32> {
        Err(-1)
    }
    fn mount_storage() -> bool {
        false
    }
    fn nickname() -> Option<String> {
        None
    }
    fn running() -> bool {
        true
    }
}

fn game_for<const PLAYERS: usize>() -> Game<TestConsole<PLAYERS>> {
    let mut game =
        Game::<TestConsole<PLAYERS>>::new(Device::default(), Device::default(), Device::default());
    let mut saved = Saved::default();
    // Seed guest saves so this test requires no mounted SD card.
    for slot in 2..=PLAYERS {
        saved
            .guests
            .insert(format!("Local Player {slot}"), Player::default());
    }
    game.start(Opened {
        seed: world::WORLD_SEED,
        saved,
    });
    game
}

fn game() -> Game<TestPlatform> {
    game_for::<4>()
}

#[test]
fn console_players_draw_selected_blocks_with_their_material_textures() {
    let mut gpu = Device {
        viewports: vec![[0.0, 0.0, 1.0, 1.0]],
        projections: vec![[640.0, 480.0]],
        ..Device::default()
    };
    let renderer = Renderer::new([640.0, 480.0], 8);
    let camera = Camera::default();
    let view = camera.view(640, 480, 8);
    let mut others = Others::default();
    for &(material, _) in world::MATERIALS {
        others.update(vec![PlayerInfo {
            id: 1,
            name: "Guest".into(),
            pose: crate::protocol::Pose::default(),
            held: material,
        }]);
        gpu.draws.clear();
        renderer.draw_players(&mut gpu, &view, camera.chunk(), &others);
        let tiles: Vec<_> = gpu
            .draws
            .iter()
            .filter_map(|draw| match draw.texture {
                Texture::Tile(tile) => Some(tile),
                _ => None,
            })
            .collect();
        let expected: Vec<_> = if world::is_sprite(material) {
            vec![crate::tiles::tile(material, 6)]
        } else {
            (0..world::boxes(material).len().max(1))
                .flat_map(|_| (0..6).map(|face| crate::tiles::tile(material, face)))
                .collect()
        };
        assert_eq!(tiles, expected, "{material}");
        assert!(
            gpu.draws
                .iter()
                .flat_map(|draw| &draw.vertices)
                .all(|vertex| {
                    vertex.position.iter().all(|v| v.is_finite())
                        && vertex.uv.iter().all(|v| (0.0..=1.0).contains(v))
                })
        );
    }
}

#[test]
fn wii_u_supports_five_players_with_four_existing_cursor_images() {
    let mut game = game_for::<5>();
    game.set_local_players(5);
    assert_eq!(game.locals.len(), 4);
    assert_eq!(game.server.as_ref().unwrap().players(), 5);
    assert_eq!(
        game.locals
            .iter()
            .map(|player| player.id)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    game.set_local_players(6);
    assert_eq!(game.locals.len(), 4);
    for pad in &mut game.controller.pads {
        pad.pointer = Some([320.0, 240.0, 0.0]);
    }
    game.draw_frame(0.0, 0.0);
    assert_eq!(
        game.gpu
            .draws
            .iter()
            .filter(|draw| matches!(draw.texture, Texture::Cursor(_)))
            .count(),
        4
    );
    game.show(None);
    game.controller.pads[4].held = super::super::input::Wiimote::UP;
    game.update_local_players(TICK, 0.0, false);
    assert_eq!(game.locals[3].camera.input.direction, [0.0, 1.0]);
    game.hosting = true;
    game.saved.guests.insert("Online".into(), Player::default());
    game.network
        .inject(network::Event::Joined(5, "Online".into()));
    game.network_events(0.0);
    assert_eq!(game.server.as_ref().unwrap().players(), 6);
    game.network.inject(network::Event::Left(5));
    game.network_events(0.0);
    assert_eq!(game.server.as_ref().unwrap().players(), 5);
    assert_eq!(game.locals[3].id, 4);
}

#[test]
fn local_players_have_independent_requests_predictions_and_saved_inventories() {
    let mut game = game();
    game.set_local_players(4);
    assert_eq!(game.locals.len(), 3);
    assert_eq!(game.server.as_ref().unwrap().players(), 4);
    let host = game.player.hotbar;
    for index in 0..3 {
        mem::swap(&mut game.player, &mut game.locals[index]);
        let mut hotbar = game.player.hotbar;
        hotbar.selected = index + 1;
        game.set_hotbar(hotbar);
        game.command("/fly on");
        mem::swap(&mut game.player, &mut game.locals[index]);
    }
    game.serve(|server, world| server.tick(world));
    assert_eq!(game.player.hotbar, host);
    assert_eq!(game.player.players.len(), 3);
    for (other, local) in game.player.players.iter().zip(&game.locals) {
        assert_eq!(other.id, local.id);
        assert_eq!(other.held, local.hotbar.material());
    }
    assert!(!game.player.camera.flying);
    for player in &game.locals {
        assert!(player.camera.flying);
    }
    game.set_local_players(1);
    assert!(game.locals.is_empty());
    assert_eq!(game.server.as_ref().unwrap().players(), 1);
    for slot in 2..=4 {
        let saved = game.saved.guests[&format!("Local Player {slot}")];
        assert_eq!(saved.hotbar.selected, slot - 1);
        assert!(saved.flying);
    }
    game.set_local_players(4);
    for (index, player) in game.locals.iter().enumerate() {
        assert_eq!(player.hotbar.selected, index + 1);
        assert!(player.camera.flying);
    }
    // Closing the host must not recursively treat local guests as network disconnects.
    game.serve(|server, world| server.stop(world));
    assert!(game.active);
}

#[test]
fn wii_local_players_from_old_overlapping_saves_are_spaced_apart() {
    let mut game = game();
    game.set_local_players(4);
    let mut positions = vec![game.player.camera.position];
    for player in &game.locals {
        for other in &positions {
            let distance =
                (player.camera.position[0] - other[0]).hypot(player.camera.position[2] - other[2]);
            assert!(distance >= 3.0);
        }
        positions.push(player.camera.position);
    }
    for slot in 2..=4 {
        assert_eq!(
            game.saved.guests[&format!("Local Player {slot}")].position,
            game.locals[slot - 2].camera.position
        );
    }
}

#[test]
fn split_screen_shares_join_chat_and_leave_messages_without_dropping_repeats() {
    let mut game = game();
    game.set_local_players(4);
    assert_eq!(
        game.messages
            .iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>(),
        [
            "Local Player 2 joined the game",
            "Local Player 3 joined the game",
            "Local Player 4 joined the game",
        ]
    );
    game.messages.clear();
    for _ in 0..2 {
        game.send(Request::Chat("Hello".into()));
    }
    assert_eq!(game.messages.len(), 2);
    assert_eq!(game.messages[0].0, game.messages[1].0);
    game.messages.clear();
    game.set_local_players(1);
    assert_eq!(
        game.messages
            .iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>(),
        [
            "Local Player 4 left the game",
            "Local Player 3 left the game",
            "Local Player 2 left the game",
        ]
    );
}

#[test]
fn local_player_count_is_only_changed_by_a_host_and_stays_in_range() {
    let mut game = game();
    game.set_local_players(0);
    game.set_local_players(5);
    assert!(game.locals.is_empty());
    game.active = false;
    game.set_local_players(2);
    assert!(game.locals.is_empty());
}

#[test]
fn local_slots_and_online_connections_remain_separate_and_share_capacity() {
    let mut game = game();
    game.set_local_players(3);
    assert_eq!(
        game.locals
            .iter()
            .map(|player| player.id)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    game.hosting = true;
    game.saved.guests.insert("Online".into(), Player::default());
    let online = LOCAL_PLAYERS as u32;
    game.network
        .inject(network::Event::Joined(online, "Online".into()));
    game.network_events(0.0);
    assert_eq!(game.server.as_ref().unwrap().players(), 4);
    game.set_local_players(4);
    assert_eq!(game.locals.len(), 2);
    assert_eq!(game.server.as_ref().unwrap().players(), 4);
    game.network.inject(network::Event::Left(online));
    game.network.inject(network::Event::Left(1));
    game.network_events(0.0);
    assert_eq!(game.server.as_ref().unwrap().players(), 3);
    assert_eq!(
        game.locals
            .iter()
            .map(|player| player.id)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    game.set_local_players(4);
    assert_eq!(game.locals[2].id, 3);
    assert_eq!(game.server.as_ref().unwrap().players(), 4);
    // A full split-screen session must also refuse an incoming online guest.
    game.network
        .inject(network::Event::Joined(online + 1, "Another".into()));
    game.network_events(0.0);
    assert_eq!(game.server.as_ref().unwrap().players(), 4);
}

#[test]
fn inventory_only_stops_its_player_and_global_pause_stops_everyone() {
    use super::super::input::Wiimote;
    let mut game = game();
    game.set_local_players(4);
    game.show(None);
    game.player.pad = Wiimote {
        pressed: Wiimote::TWO,
        ..Wiimote::default()
    }
    .pad(Context::Play);
    game.update_player(0.0, 0.0);
    assert!(game.player.inventory);
    game.controller.pads[1].stick = Some([0.0, 1.0]);
    game.controller.pads[1].held = Wiimote::UP;
    game.update_local_players(TICK, 0.0, false);
    assert_eq!(game.locals[0].camera.input.direction, [0.0, 1.0]);
    game.show(Some(Page::Pause));
    game.update_local_players(TICK, 0.0, false);
    assert_eq!(game.locals[0].camera.input, Input::default());
    game.player.pad.pointer = Some([320.0, 240.0, 0.0]);
    game.map_pointer(0);
    assert_eq!(game.player.pad.pointer, Some([320.0, 240.0, 0.0]));
    game.draw_frame(0.0, 0.0);
    assert_eq!(game.gpu.viewports.last(), Some(&[0.0, 0.0, 1.0, 1.0]));
    assert!(
        game.gpu
            .projections
            .last()
            .unwrap()
            .iter()
            .zip([640.0, 480.0])
            .all(|(actual, expected)| (actual - expected).abs() < 0.001)
    );
    game.set_local_players(2);
    game.show(Some(Page::Pause));
    game.draw_frame(0.0, 0.0);
    assert_eq!(game.gpu.viewports.last(), Some(&[0.0, 0.0, 1.0, 1.0]));
    assert!(
        game.gpu
            .projections
            .last()
            .unwrap()
            .iter()
            .zip([640.0, 480.0])
            .all(|(actual, expected)| (actual - expected).abs() < 0.001)
    );
    assert!(
        game.gpu
            .projections
            .iter()
            .any(|size| (size[0] - 1280.0).abs() < 0.001 && (size[1] - 480.0).abs() < 0.001)
    );
}

#[test]
fn secondary_inventory_tools_and_chat_are_local_and_pause_is_shared() {
    use super::super::input::Wiimote;

    for primary_size in [None, Some([854.0, 480.0])] {
        for player in 1..=4 {
            let mut game = game_for::<5>();
            game.gpu.primary_size = primary_size;
            game.set_local_players(5);
            game.show(None);
            game.controller.pads[player].pressed = Wiimote::TWO;
            game.update_local_players(0.0, 0.0, false);
            assert!(game.locals[player - 1].inventory);
            assert!(!game.player.inventory);
            assert!(game.player.menu.is_none());
            let host_hotbar = game.player.hotbar;
            let other_hotbars: Vec<_> = game.locals.iter().map(|p| p.hotbar).collect();
            game.locals[player - 1].focus = 1;
            game.controller.pads[player].pressed = Wiimote::A;
            game.update_local_players(0.0, 0.0, false);
            assert_eq!(game.player.hotbar, host_hotbar);
            for (index, other) in game.locals.iter().enumerate() {
                if index == player - 1 {
                    assert_eq!(other.hotbar.material(), world::MATERIALS[1].0);
                } else {
                    assert_eq!(other.hotbar, other_hotbars[index]);
                }
            }
            game.gpu.draws.clear();
            game.draw_frame(0.0, 0.0);
            let inventories: Vec<_> = game
                .gpu
                .draws
                .iter()
                .filter(|draw| {
                    draw.texture == Texture::None
                        && draw.vertices.iter().all(|v| v.color == 0x0000_00aa)
                })
                .collect();
            assert_eq!(inventories.len(), 1);
            assert!(!inventories[0].primary_screen);
            let screen_players = if primary_size.is_some() { 4 } else { 5 };
            let view = if primary_size.is_some() {
                player - 1
            } else {
                player
            };
            assert_eq!(inventories[0].viewport, viewport(screen_players, view));

            game.controller.pads[player].pressed = Wiimote::TWO;
            game.update_local_players(0.0, 0.0, false);
            assert!(!game.locals[player - 1].inventory);
            game.controller.pads[player].pressed = Wiimote::MINUS;
            game.update_local_players(0.0, 0.0, false);
            assert_eq!(
                game.locals[player - 1].menu.as_ref().unwrap().page,
                Page::Tools
            );
            assert!(game.player.menu.is_none());
            mem::swap(&mut game.player, &mut game.locals[player - 1]);
            game.menu_action(Page::Tools, Action::Tool(5));
            game.show(Some(Page::Tools));
            game.menu_action(Page::Tools, Action::Tool(7));
            game.player.menu.as_mut().unwrap().text = "/fly off".into();
            mem::swap(&mut game.player, &mut game.locals[player - 1]);
            game.serve(|server, world| server.tick(world));
            assert!(game.locals[player - 1].camera.flying);
            assert!(!game.player.camera.flying);
            assert_eq!(
                game.locals[player - 1].menu.as_ref().unwrap().page,
                Page::Chat
            );
            game.controller.pads[player].pressed = Wiimote::PLUS;
            game.update_local_players(0.0, 0.0, false);
            assert!(game.locals[player - 1].menu.is_none());
            assert!(game.player.menu.is_none());
            game.serve(|server, world| server.tick(world));
            assert!(!game.locals[player - 1].camera.flying);

            game.update_local_players(0.0, 0.0, false);
            assert_eq!(game.page(), Some(Page::Pause));
            game.update_controls(0.0, 0.0);
            assert!(game.player.menu.is_none());
            assert_eq!(game.player_index, 0);
        }
    }
}

#[test]
fn usb_slash_commands_toggle_flight_on_both_consoles() {
    use super::super::desktop::{Desktop, DesktopEvents};

    fn check<const PLAYERS: usize>() {
        let events = DesktopEvents::new();
        let mut game = game_for::<PLAYERS>();
        game.show(None);
        game.controller.desktop = Some(Desktop::new([640.0, 480.0]));
        for expected in [true, false] {
            for code in [0x38, 9, 15, 28, 0x28] {
                events.key(code, true, None);
                events.key(code, false, None);
                game.controller.desktop.as_mut().unwrap().poll(&events, 0.0);
                game.player.pad = game.controller.desktop(game.context());
                game.update_controls(TICK, 0.0);
            }
            assert!(game.player.menu.is_none());
            game.serve(|server, world| server.tick(world));
            assert_eq!(game.player.camera.flying, expected);
            assert!(game.messages.iter().any(|(message, _)| {
                message == if expected { "Flying on" } else { "Flying off" }
            }));
        }
    }
    check::<4>();
    check::<5>();
}

#[test]
fn slash_commands_keep_characters_received_in_the_opening_frame() {
    use super::super::desktop::{Desktop, DesktopEvents};

    let events = DesktopEvents::new();
    let mut game = game();
    game.show(None);
    let mut desktop = Desktop::new([640.0, 480.0]);
    for code in [0x38, 9, 15, 28] {
        events.key(code, true, None);
        events.key(code, false, None);
    }
    desktop.poll(&events, 0.0);
    game.controller.desktop = Some(desktop);
    game.player.pad = game.controller.desktop(Context::Play);
    game.update_controls(TICK, 0.0);
    assert_eq!(game.player.menu.as_ref().unwrap().text, "/fly");
    events.key(0x28, true, None);
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.1);
    game.player.pad = game.controller.desktop(Context::Menu);
    game.update_controls(TICK, 0.1);
    game.serve(|server, world| server.tick(world));
    assert!(game.player.camera.flying);
}

#[test]
fn on_screen_slash_commands_toggle_flight_on_both_consoles() {
    fn check<const PLAYERS: usize>() {
        let mut game = game_for::<PLAYERS>();
        for expected in [true, false] {
            game.show(Some(Page::Chat));
            // The on-screen keys for /fly.
            for index in [46, 29, 34, 18] {
                game.menu_action(Page::Chat, Action::Key(index));
            }
            assert_eq!(game.player.menu.as_ref().unwrap().text, "/fly");
            game.menu_action(Page::Chat, Action::Enter);
            assert!(game.player.menu.is_none());
            game.serve(|server, world| server.tick(world));
            assert_eq!(game.player.camera.flying, expected);
        }
    }
    check::<4>();
    check::<5>();
}

#[test]
fn desktop_number_keys_assign_the_hovered_inventory_block() {
    let mut game = game();
    game.show(None);
    game.player.inventory = true;
    let left = (game.control_size()[0] - CELL * COLUMNS as f32) / 2.0;
    let mut pad = Pad::default();
    pad.hotbar = Some(2);
    pad.pointer = Some([left + CELL * 1.5, INVENTORY_TOP + CELL / 2.0, 0.0]);
    game.player.pad = pad;
    game.inventory();
    assert_eq!(game.player.hotbar.selected, 0);
    assert_eq!(game.player.hotbar.slots[2], world::MATERIALS[1].0);
}

#[test]
fn inventory_number_keys_do_not_assign_empty_cells() {
    let mut game = game();
    game.show(None);
    game.player.inventory = true;
    game.player.focus = world::MATERIALS.len() - 1;
    let empty = world::MATERIALS.len() - page_start(game.player.focus);
    assert!(empty < INVENTORY_PAGE);
    let left = (game.control_size()[0] - CELL * COLUMNS as f32) / 2.0;
    let hotbar = game.player.hotbar;
    game.player.pad.hotbar = Some(2);
    game.player.pad.pointer = Some([
        left + CELL * ((empty % COLUMNS) as f32 + 0.5),
        INVENTORY_TOP + CELL * ((empty / COLUMNS) as f32 + 0.5),
        0.0,
    ]);
    game.inventory();
    assert_eq!(game.player.hotbar.slots, hotbar.slots);
    assert_eq!(game.player.hotbar.selected, 2);
}

#[test]
fn usb_mouse_wheel_scrolls_shared_lists_without_moving_the_pointer() {
    use super::super::desktop::{Desktop, DesktopEvents};

    let events = DesktopEvents::new();
    let mut game = game();
    game.show(Some(Page::Worlds));
    game.player.menu.as_mut().unwrap().set_rows(
        (0..12)
            .map(|index| Row {
                title: format!("World {index}"),
                details: String::new(),
                enabled: true,
            })
            .collect(),
        None,
    );
    let mut desktop = Desktop::new([640.0, 480.0]);
    events.mouse(0, 0, 0, -1);
    desktop.poll(&events, 0.0);
    game.controller.desktop = Some(desktop);
    game.update_controls(0.0, 0.0);
    let layout = Layout::new(
        game.player.menu.as_ref().unwrap(),
        TestPlatform::MENU,
        game.control_size(),
        [0.0; 4],
    );
    assert!(!layout.actions().any(|action| action == Action::Row(0)));
    assert!(layout.actions().any(|action| action == Action::Row(1)));
}

#[test]
fn usb_desktop_controls_only_p1_and_types_chat_with_a_mouse_cursor() {
    use super::super::desktop::{Desktop, DesktopEvents};

    let events = DesktopEvents::new();
    let mut game = game_for::<5>();
    game.gpu.primary_size = Some([854.0, 480.0]);
    game.set_local_players(2);
    game.show(None);
    let mut desktop = Desktop::new([854.0, 480.0]);
    events.key(26, true, None);
    events.mouse(0, 20, -10, 0);
    desktop.poll(&events, 0.0);
    game.controller.desktop = Some(desktop);
    let yaw = game.player.camera.yaw;
    let pitch = game.player.camera.pitch;
    game.player.pad = game.controller.desktop(Context::Play);
    game.update_controls(TICK, 0.0);
    game.tick_player(TICK);
    assert_eq!(game.player.camera.input.direction, [0.0, 1.0]);
    assert_eq!(game.locals[0].camera.input.direction, [0.0; 2]);
    assert!(
        (game.player.camera.yaw - (yaw + 0.04).rem_euclid(TAU)).abs() < 0.001,
        "yaw before {yaw}, after {}",
        game.player.camera.yaw
    );
    assert!((game.player.camera.pitch - pitch - 0.02).abs() < 0.001);
    events.key(26, false, None);
    events.key(8, true, None);
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.1);
    game.player.pad = game.controller.desktop(Context::Play);
    game.update_controls(TICK, 0.1);
    assert!(game.player.inventory);
    assert!(!game.locals[0].inventory);
    game.gpu.draws.clear();
    game.draw_frame(0.1, 0.0);
    let arrows: Vec<_> = game
        .gpu
        .draws
        .iter()
        .filter(|draw| draw.texture == Texture::Mouse)
        .collect();
    assert_eq!(arrows.len(), 1);
    assert!(arrows[0].primary_screen);
    let pointer = game.controller.mouse_pointer().unwrap();
    assert_eq!(arrows[0].vertices[0].position[0] + 4.5, pointer[0]);
    assert_eq!(arrows[0].vertices[0].position[1] + 4.5, pointer[1]);
    assert_eq!(
        arrows[0].vertices[1].position[0] - arrows[0].vertices[0].position[0],
        48.0
    );
    events.key(8, false, None);
    events.key(0x29, true, None);
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.2);
    game.player.pad = game.controller.desktop(Context::Inventory);
    game.update_controls(TICK, 0.2);
    assert!(!game.player.inventory);
    events.key(0x29, false, None);
    events.key(23, true, None);
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.3);
    game.player.pad = game.controller.desktop(Context::Play);
    game.update_controls(TICK, 0.3);
    assert_eq!(game.page(), Some(Page::Chat));
    events.key(23, false, None);
    for code in [11, 8, 15, 15, 18] {
        events.key(code, true, None);
        events.key(code, false, None);
    }
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.4);
    game.player.pad = game.controller.desktop(Context::Menu);
    game.update_controls(TICK, 0.4);
    assert_eq!(game.player.menu.as_ref().unwrap().text, "hello");
    assert!(game.locals[0].menu.is_none());
    events.key(0x28, true, None);
    game.controller.desktop.as_mut().unwrap().poll(&events, 0.5);
    game.player.pad = game.controller.desktop(Context::Menu);
    game.update_controls(TICK, 0.5);
    assert!(game.player.menu.is_none());
    assert!(
        game.messages
            .iter()
            .any(|(message, _)| message.ends_with(": hello"))
    );
}

#[test]
fn mouse_hotspot_is_the_opaque_upper_left_tip_of_the_original_png() {
    let image = image::decode(include_bytes!("../../../assets/ui/mouse.png")).unwrap();
    assert_eq!([image.width(), image.height()], [64, 64]);
    let pixels = image.pixels();
    assert!(pixels[(6 * 64 + 6) * 4 + 3] >= 128);
    assert!(pixels[(5 * 64 + 5) * 4 + 3] < 128);
}

#[test]
fn all_connected_controllers_can_navigate_main_menus_without_joining() {
    use super::super::input::Wiimote;

    fn check<const PLAYERS: usize>(primary: Option<[f32; 2]>) {
        for controller in 0..PLAYERS {
            let mut game = game_for::<PLAYERS>();
            game.gpu.primary_size = primary;
            game.show(Some(Page::Title));
            assert!(game.locals.is_empty());
            let layout = Layout::new(
                game.player.menu.as_ref().unwrap(),
                TestPlatform::MENU,
                game.control_size(),
                [0.0; 4],
            );
            let first = game.player.menu.as_ref().unwrap().focused(&layout);
            game.controller.pads[controller].pressed = Wiimote::DOWN;
            game.update_controls(0.0, 0.0);
            assert_ne!(game.player.menu.as_ref().unwrap().focused(&layout), first);
            game.controller.pads[controller].pressed = Wiimote::UP;
            game.update_controls(0.0, 0.0);
            assert_eq!(game.player.menu.as_ref().unwrap().focused(&layout), first);
            game.controller.pads[controller].pressed = Wiimote::A;
            game.update_controls(0.0, 0.0);
            assert_eq!(game.page(), Some(Page::Worlds));
            game.controller.pads[controller].pressed = Wiimote::B;
            game.update_controls(0.0, 0.0);
            assert_eq!(game.page(), Some(Page::Title));
            game.show(None);
            game.controller.pads[controller].pressed = Wiimote::PLUS;
            game.player.pad = game.controller.read_player(0, Context::Play);
            game.update_controls(0.0, 0.0);
            assert_eq!(game.page(), Some(Page::Pause));
            game.update_controls(0.0, 0.0);
            assert!(game.player.menu.is_none());
        }
    }
    check::<4>(None);
    check::<5>(Some([854.0, 480.0]));
}

#[test]
fn each_remote_can_click_shared_settings_using_its_own_pointer() {
    use super::super::input::Wiimote;

    for primary in [None, Some([854.0, 480.0])] {
        for controller in 1..5 {
            let mut game = game_for::<5>();
            game.gpu.primary_size = primary;
            game.show(Some(Page::Pause));
            let size = game.control_size();
            let layout = Layout::new(
                game.player.menu.as_ref().unwrap(),
                TestPlatform::MENU,
                size,
                [0.0; 4],
            );
            let y = (0..480)
                .find(|&y| layout.action_at([size[0] / 2.0, y as f32]) == Some(Action::Settings))
                .unwrap() as f32;
            game.controller.pads[controller].pointer = Some([320.0, y, 0.0]);
            game.update_controls(0.0, 0.0);
            game.controller.pads[controller].pressed = Wiimote::A;
            game.update_controls(0.0, 0.0);
            assert_eq!(game.page(), Some(Page::Settings));
            game.controller.pads[controller].pressed = Wiimote::B;
            game.update_controls(0.0, 0.0);
            assert_eq!(game.page(), Some(Page::Pause));
        }
    }
}

#[test]
fn an_unassigned_remote_can_change_the_split_screen_player_count() {
    use super::super::input::Wiimote;

    let mut game = game_for::<5>();
    game.gpu.primary_size = Some([854.0, 480.0]);
    game.set_local_players(2);
    for action in [Action::SplitScreen, Action::LocalPlayers(3)] {
        let size = game.control_size();
        let layout = Layout::new(
            game.player.menu.as_ref().unwrap(),
            TestPlatform::MENU,
            size,
            [0.0; 4],
        );
        let y = (0..480)
            .find(|&y| layout.action_at([size[0] / 2.0, y as f32]) == Some(action))
            .unwrap();
        game.controller.pads[4].pointer = Some([320.0, y as f32, 0.0]);
        game.controller.pads[4].pressed = Wiimote::A;
        game.update_controls(0.0, 0.0);
    }
    assert_eq!(game.locals.len(), 2);
    assert_eq!(game.page(), Some(Page::Pause));
}

#[test]
fn resuming_with_a_secondary_remote_does_not_also_place_a_block() {
    use super::super::input::Wiimote;

    let mut game = game();
    game.set_local_players(2);
    game.controller.pads[1].pressed = Wiimote::A;
    game.controller.pads[1].held = Wiimote::A | Wiimote::UP;
    game.update_controls(TICK, 0.0);
    assert!(game.player.menu.is_none());
    assert_eq!(game.locals[0].camera.input, Input::default());
    assert!(!game.locals[0].pad.pressed(Button::Place));
}

#[test]
fn stationary_shared_cursors_do_not_override_another_controllers_dpad() {
    use super::super::input::Wiimote;

    let mut game = game();
    game.show(Some(Page::Pause));
    let layout = Layout::new(
        game.player.menu.as_ref().unwrap(),
        TestPlatform::MENU,
        game.control_size(),
        [0.0; 4],
    );
    let first = layout.actions().next().unwrap();
    let y = (0..480)
        .find(|&y| layout.action_at([320.0, y as f32]) == Some(first))
        .unwrap();
    game.controller.pads[0].pointer = Some([320.0, y as f32, 0.0]);
    game.update_controls(0.0, 0.0);
    game.controller.pads[3].pressed = Wiimote::DOWN;
    game.update_controls(0.0, 0.0);
    let focused = game.player.menu.as_ref().unwrap().focused(&layout);
    assert_ne!(focused, Some(first));
    game.controller.pads[3].pressed = 0;
    game.update_controls(0.0, 0.0);
    assert_eq!(game.player.menu.as_ref().unwrap().focused(&layout), focused);
}

#[test]
fn local_overlays_can_be_open_together_while_other_players_keep_moving() {
    use super::super::input::Wiimote;

    let mut game = game_for::<5>();
    game.gpu.primary_size = Some([854.0, 480.0]);
    game.set_local_players(5);
    game.show(None);
    game.player.inventory = true;
    game.controller.pads[1].pressed = Wiimote::MINUS;
    game.controller.pads[2].pressed = Wiimote::TWO;
    game.controller.pads[3].pressed = Wiimote::MINUS;
    game.controller.pads[4].held = Wiimote::UP;
    game.update_local_players(TICK, 0.0, false);
    assert!(game.player.inventory);
    assert_eq!(game.locals[0].menu.as_ref().unwrap().page, Page::Tools);
    assert!(game.locals[1].inventory);
    assert_eq!(game.locals[2].menu.as_ref().unwrap().page, Page::Tools);
    assert_eq!(game.locals[3].camera.input.direction, [0.0, 1.0]);
    for remote in &mut game.controller.pads {
        remote.pressed = 0;
    }
    game.show(Some(Page::Pause));
    game.update_local_players(TICK, 0.0, false);
    assert!(
        game.locals
            .iter()
            .all(|player| player.camera.input == Input::default())
    );
    assert_eq!(game.locals[0].menu.as_ref().unwrap().page, Page::Tools);
    assert!(game.locals[1].inventory);
    game.show(None);
    game.update_local_players(TICK, 0.0, false);
    assert_eq!(game.locals[3].camera.input.direction, [0.0, 1.0]);
}

#[test]
fn a_stationary_pointer_does_not_undo_dpad_navigation() {
    use super::super::input::Wiimote;

    let mut game = game();
    game.show(Some(Page::Pause));
    let layout = Layout::new(
        game.player.menu.as_ref().unwrap(),
        TestPlatform::MENU,
        game.control_size(),
        [0.0; 4],
    );
    let first = layout.actions().next().unwrap();
    let last = layout.actions().last().unwrap();
    let pointer = (0..480)
        .find_map(|y| {
            (0..640).find_map(|x| {
                (layout.action_at([x as f32, y as f32]) == Some(first))
                    .then_some([x as f32, y as f32, 0.0])
            })
        })
        .unwrap();
    let mut remote = Wiimote {
        pointer: Some(pointer),
        pressed: Wiimote::UP,
        ..Wiimote::default()
    };
    game.player.pad = remote.pad(Context::Menu);
    game.menu();
    assert_eq!(
        game.player.menu.as_ref().unwrap().focused(&layout),
        Some(last)
    );
    remote.pressed = 0;
    game.player.pad = remote.pad(Context::Menu);
    game.menu();
    assert_eq!(
        game.player.menu.as_ref().unwrap().focused(&layout),
        Some(last)
    );
    game.show(None);
    game.player.inventory = true;
    let x = (game.control_size()[0] - CELL * COLUMNS as f32) / 2.0 + CELL / 2.0;
    remote.pointer = Some([x, INVENTORY_TOP + CELL / 2.0, 0.0]);
    remote.pressed = Wiimote::RIGHT;
    game.player.pad = remote.pad(Context::Inventory);
    game.inventory();
    assert_eq!(game.player.focus, 1);
    remote.pressed = 0;
    game.player.pad = remote.pad(Context::Inventory);
    game.inventory();
    assert_eq!(game.player.focus, 1);
}

#[test]
fn connected_remote_cursors_are_visible_before_enabling_split_screen() {
    let mut game = game();
    game.show(Some(Page::Title));
    assert!(game.locals.is_empty());
    for (index, remote) in game.controller.pads[..4].iter_mut().enumerate() {
        remote.pointer = Some([100.0 + index as f32 * 100.0, 200.0, 0.0]);
    }
    game.gpu.draws.clear();
    game.draw_frame(0.0, 0.0);
    let cursors: Vec<_> = game
        .gpu
        .draws
        .iter()
        .filter_map(|draw| {
            if let Texture::Cursor(index) = draw.texture {
                Some(index)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(cursors, [3, 2, 1, 0]);
    game.controller.pads[2].pointer = None;
    game.gpu.draws.clear();
    game.draw_frame(0.0, 0.0);
    assert!(
        !game
            .gpu
            .draws
            .iter()
            .any(|draw| draw.texture == Texture::Cursor(2))
    );
}

#[test]
fn secondary_remotes_move_with_the_dpad_and_look_with_the_nunchuk() {
    use super::super::input::Wiimote;

    let mut game = game_for::<5>();
    game.set_local_players(5);
    game.show(None);
    for remote in &mut game.controller.pads[1..] {
        remote.held = Wiimote::UP;
        remote.stick = Some([0.0, 0.5]);
    }
    game.update_local_players(TICK, 0.0, false);
    for player in &game.locals {
        assert!(!player.camera.input.fast);
        assert_eq!(player.camera.input.direction, [0.0, 1.0]);
    }
    assert!(!game.player.camera.input.fast);
}

#[test]
fn numbered_menu_cursors_are_visible_for_connected_remotes() {
    use super::super::input::Wiimote;
    let mut game = game();
    for count in 2..=LOCAL_PLAYERS {
        game.set_local_players(count);
        let layout = Layout::new(
            game.player.menu.as_ref().unwrap(),
            TestPlatform::MENU,
            game.gpu.size(),
            [0.0; 4],
        );
        let settings_y = (0..480)
            .find(|&y| layout.action_at([320.0, y as f32]) == Some(Action::Settings))
            .unwrap() as f32;
        game.controller.pads[0].pointer = Some([20.0, 30.0, 0.0]);
        game.player.pad = game.controller.read_player(0, Context::Menu);
        game.menu();
        for pad in game.controller.pads.iter_mut().take(count).skip(1) {
            *pad = Wiimote {
                pointer: Some([320.0, settings_y, 0.0]),
                pressed: Wiimote::A,
                held: Wiimote::A,
                ..Wiimote::default()
            };
        }
        game.gpu.draws.clear();
        game.draw_frame(0.0, 0.0);
        let cursors: Vec<_> = game
            .gpu
            .draws
            .iter()
            .filter_map(|draw| match draw.texture {
                Texture::Cursor(player) => Some((player, draw)),
                _ => None,
            })
            .collect();
        assert_eq!(
            cursors
                .iter()
                .map(|(player, _)| *player)
                .collect::<Vec<_>>(),
            (0..count).rev().collect::<Vec<_>>()
        );
        for (player, draw) in cursors {
            assert_eq!(draw.viewport, [0.0, 0.0, 1.0, 1.0]);
            let pointer = game.controller.pads[player].pointer.unwrap();
            assert_eq!(
                draw.vertices[0].position,
                [pointer[0] - 24.0, pointer[1] - 24.0, 0.0]
            );
        }
        game.controller.pads[count - 1].pointer = None;
        game.gpu.draws.clear();
        game.draw_frame(0.0, 0.0);
        assert!(
            !game
                .gpu
                .draws
                .iter()
                .any(|draw| draw.texture == Texture::Cursor(count - 1))
        );
        game.show(None);
        game.gpu.draws.clear();
        game.draw_frame(0.0, 0.0);
        assert!(
            !game
                .gpu
                .draws
                .iter()
                .any(|draw| matches!(draw.texture, Texture::Cursor(_)))
        );
    }
}

#[test]
fn numbered_cursors_follow_tilt_without_moving_the_pointer_tip() {
    let mut game = game();
    game.set_local_players(LOCAL_PLAYERS);
    let diagonal = 24.0 / 2.0_f32.sqrt();
    for (angle, top) in [
        (0.0, [0.0, -24.0]),
        (45.0, [diagonal, -diagonal]),
        (90.0, [24.0, 0.0]),
        (-45.0, [-diagonal, -diagonal]),
        (-90.0, [-24.0, 0.0]),
        (180.0, [0.0, 24.0]),
    ] {
        for (player, pad) in game.controller.pads.iter_mut().enumerate() {
            pad.pointer = Some([100.0 + player as f32 * 80.0, 240.0, angle]);
        }
        game.gpu.draws.clear();
        game.draw_frame(0.0, 0.0);
        for player in 0..LOCAL_PLAYERS {
            let draw = game
                .gpu
                .draws
                .iter()
                .find(|draw| draw.texture == Texture::Cursor(player))
                .unwrap();
            let pointer = game.controller.pads[player].pointer.unwrap();
            for axis in 0..2 {
                let center = draw
                    .vertices
                    .iter()
                    .map(|vertex| vertex.position[axis])
                    .sum::<f32>()
                    / 4.0;
                assert!((center - pointer[axis]).abs() < 0.001);
                let edge =
                    (draw.vertices[0].position[axis] + draw.vertices[1].position[axis]) / 2.0;
                assert!((edge - pointer[axis] - top[axis]).abs() < 0.001);
            }
        }
    }
}

#[test]
fn chat_and_debug_info_are_drawn_once_across_the_full_screen() {
    let mut game = game();
    game.settings.game.show_stats = true;
    for count in 1..=LOCAL_PLAYERS {
        game.set_local_players(count);
        game.messages.clear();
        game.messages.push_back(("Expired".into(), -CHAT_TIME));
        game.messages.push_back(("First message".into(), 0.0));
        game.messages.push_back(("Second message".into(), 0.5));
        game.gpu.draws.clear();
        game.draw_frame(1.0, 0.0);
        let rows: Vec<_> = game
            .gpu
            .draws
            .iter()
            .filter(|draw| {
                draw.texture == Texture::None
                    && draw.vertices.iter().all(|v| v.color == 0x0000_00c0)
            })
            .collect();
        assert_eq!(rows.len(), 2);
        for draw in &rows {
            assert_eq!(draw.viewport, [0.0, 0.0, 1.0, 1.0]);
            assert!((draw.size[0] - 640.0).abs() < 0.001);
            assert!((draw.size[1] - 480.0).abs() < 0.001);
            assert_eq!(
                draw.vertices[1].position[0] - draw.vertices[0].position[0],
                624.0
            );
        }
        assert_eq!(rows[0].vertices[0].position[1], 406.0);
        assert_eq!(rows[1].vertices[0].position[1], 382.0);
        // While paused, all text (including debug information) belongs to the global UI.
        assert!(
            game.gpu
                .draws
                .iter()
                .filter(|draw| draw.texture == Texture::Font)
                .all(|draw| draw.viewport == [0.0, 0.0, 1.0, 1.0])
        );
        game.gpu.draws.clear();
        game.draw_frame(CHAT_TIME + 1.0, 0.0);
        assert!(
            !game
                .gpu
                .draws
                .iter()
                .any(|draw| draw.texture == Texture::None
                    && draw.vertices.iter().all(|v| v.color == 0x0000_00c0))
        );
    }
}

#[test]
fn separate_primary_screen_draws_one_full_view_with_chat_menus_and_inventory() {
    let mut game = game_for::<5>();
    let primary_size = [854.0, 480.0];
    game.gpu.primary_size = Some(primary_size);
    game.settings.game.show_stats = true;
    for count in 1..=5 {
        game.set_local_players(count);
        game.messages.clear();
        game.messages.push_back(("Shared chat".into(), 0.0));
        for context in [Context::Play, Context::Menu, Context::Inventory] {
            game.show(if context == Context::Menu {
                Some(Page::Pause)
            } else {
                None
            });
            game.player.inventory = context == Context::Inventory;
            game.player.swing = 0.5;
            game.gpu.draws.clear();
            game.gpu.viewports.clear();
            game.draw_frame(1.0, 0.1);
            assert!((game.player.swing - 0.4).abs() < 0.001);
            let screen_players = (count - 1).max(1);
            assert_eq!(
                &game.gpu.viewports[..screen_players],
                &(0..screen_players)
                    .map(|index| viewport(screen_players, index))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                &game.gpu.viewports[screen_players..],
                &[[0.0, 0.0, 1.0, 1.0]; 2]
            );
            for primary in [false, true] {
                let size = if primary {
                    primary_size
                } else {
                    [640.0, 480.0]
                };
                let draws: Vec<_> = game
                    .gpu
                    .draws
                    .iter()
                    .filter(|draw| draw.primary_screen == primary)
                    .collect();
                assert!(!draws.is_empty());
                let rows: Vec<_> = draws
                    .iter()
                    .filter(|draw| {
                        draw.texture == Texture::None
                            && draw.vertices.iter().all(|v| v.color == 0x0000_00c0)
                    })
                    .collect();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].viewport, [0.0, 0.0, 1.0, 1.0]);
                assert!((rows[0].size[0] - size[0]).abs() < 0.001);
                assert_eq!(
                    rows[0].vertices[1].position[0] - rows[0].vertices[0].position[0],
                    size[0] - 16.0
                );
                if primary {
                    assert!(
                        draws
                            .iter()
                            .all(|draw| draw.viewport == [0.0, 0.0, 1.0, 1.0])
                    );
                    assert!(
                        draws
                            .iter()
                            .all(|draw| (draw.size[0] - size[0]).abs() < 0.001
                                && (draw.size[1] - size[1]).abs() < 0.001)
                    );
                }
                if context == Context::Inventory {
                    assert_eq!(
                        draws.iter().any(|draw| draw.texture == Texture::None
                            && draw.vertices.iter().all(|v| v.color == 0x0000_00aa)),
                        primary || count == 1
                    );
                }
                if context != Context::Play {
                    assert!(
                        draws
                            .iter()
                            .filter(|draw| draw.texture == Texture::Font)
                            .all(|draw| draw.viewport == [0.0, 0.0, 1.0, 1.0])
                    );
                }
            }
        }
    }
}

#[test]
fn separate_primary_screen_uses_full_screen_touch_coordinates() {
    let mut game = game_for::<5>();
    game.gpu.primary_size = Some([854.0, 480.0]);
    game.set_local_players(2);
    game.show(None);
    game.player.pad.pointer = Some([427.0, 450.0, 0.0]);
    game.map_pointer(0);
    assert_eq!(game.player.pad.pointer, Some([427.0, 450.0, 0.0]));
    assert_eq!(game.hotbar_slot(game.player.pad.pointer, true), Some(4));
    game.player.pad.pointer = Some([320.0, 450.0, 0.0]);
    game.map_pointer(1);
    assert_eq!(game.player.pad.pointer, Some([320.0, 450.0, 0.0]));
    assert_eq!(game.hotbar_slot(game.player.pad.pointer, false), Some(4));
    for count in 2..=5 {
        game.set_local_players(count);
        game.show(None);
        for index in 1..count {
            game.player.pad.pointer = Some([320.0, 450.0, 0.0]);
            game.map_pointer(index);
            let width = if count == 3 { 1280.0 } else { 640.0 };
            assert_eq!(game.view_size(), [width, 480.0]);
            assert_eq!(game.player.pad.pointer, Some([width / 2.0, 450.0, 0.0]));
            assert_eq!(game.hotbar_slot(game.player.pad.pointer, false), Some(4));
        }
    }
    game.player.inventory = true;
    assert_eq!(game.hotbar_slot(Some([427.0, 450.0, 0.0]), true), Some(4));
    game.show(Some(Page::Pause));
    assert_eq!(game.control_size(), [854.0, 480.0]);
    let layout = Layout::new(
        game.player.menu.as_ref().unwrap(),
        TestPlatform::MENU,
        game.control_size(),
        [0.0; 4],
    );
    let y = (0..480)
        .find(|&y| layout.action_at([427.0, y as f32]) == Some(Action::Settings))
        .unwrap() as f32;
    game.player.pad.pointer = Some([427.0, y, 0.0]);
    game.menu();
    assert_eq!(
        game.player.menu.as_ref().unwrap().focused(&layout),
        Some(Action::Settings)
    );
}

#[test]
fn split_viewports_are_disjoint_and_keep_hud_coordinates_readable() {
    for count in 1..=5 {
        let views: Vec<_> = (0..count).map(|index| viewport(count, index)).collect();
        for (index, &[x, y, w, h]) in views.iter().enumerate() {
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 1.0 && y + h <= 1.0);
            for &[ox, oy, ow, oh] in &views[index + 1..] {
                assert!(x + w <= ox || ox + ow <= x || y + h <= oy || oy + oh <= y);
            }
        }
    }
    let mut game = game();
    game.set_local_players(2);
    assert_eq!(game.view_size(), [1280.0, 480.0]);
    game.show(None);
    game.player.pad.pointer = Some([320.0, 240.0, 0.0]);
    game.map_pointer(0);
    assert_eq!(game.player.pad.pointer, Some([640.0, 240.0, 0.0]));
    game.set_local_players(4);
    assert_eq!(game.view_size(), [640.0, 480.0]);
}

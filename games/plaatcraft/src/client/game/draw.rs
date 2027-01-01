/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Drawing the views of the local players, the chat, the menus and the inventory.

use super::{CELL, COLUMNS, Game, INVENTORY_PAGE, INVENTORY_TOP, SWING_DURATION, page_start};
use crate::client::hud::{Hud, text_width};
use crate::client::input::Context;
use crate::client::light::NIGHT_DAYLIGHT;
use crate::client::platform::{Controller, Gpu, Platform};
use crate::client::render::Renderer;
use crate::hotbar::{Hotbar, name};
use crate::menu::Layout;
use crate::world;

const NAME_DURATION: f32 = 2.0;
pub(super) const CHAT_TIME: f32 = 8.0;

impl<P: Platform> Game<P> {
    fn draw_player(&mut self, now: f32, dt: f32) {
        self.player.others.update(self.player.players.clone());
        self.player.others.animate(dt);
        self.player.swing = (self.player.swing - dt).max(0.0);
        let count = self.screen_players();
        let offset = self.locals.len() + 1 - count;
        if let Some(index) = self.player_index.checked_sub(offset) {
            self.draw_view(viewport(count, index), self.view_size(), now);
        }
    }

    fn draw_view(&mut self, rect: [f32; 4], size: [f32; 2], now: f32) {
        self.gpu.viewport(rect);
        self.renderer = Renderer::new(size, self.stream.distance());
        self.render(now, size);
        if !self.global_menu() {
            self.draw_menu_overlay(size, false);
        }
    }

    pub(super) fn draw_frame(&mut self, now: f32, dt: f32) {
        let daylight = if self.night { NIGHT_DAYLIGHT } else { 1.0 };
        self.gpu.begin([0; 3], daylight, now);
        self.draw_player(now, dt);
        for index in 0..self.locals.len() {
            self.as_local(index, |game| game.draw_player(now, dt));
        }
        self.gpu.viewport([0.0, 0.0, 1.0, 1.0]);
        self.draw_overlay(now, self.gpu.size());
        if let Some(size) = self.gpu.primary_screen_size() {
            self.gpu.begin_primary_screen();
            self.draw_view([0.0, 0.0, 1.0, 1.0], size, now);
            self.draw_overlay(now, size);
        }
        self.gpu.present();
    }

    // The block grid of the inventory, the consoles' version of the desktop inventory.
    fn draw_inventory(hud: &mut Hud<'_, P::Gpu>, focus: usize, hotbar: &Hotbar, help: &str) {
        hud.rect(0.0, 0.0, hud.width, hud.height, 0x0000_00aa);
        hud.label(
            "Inventory",
            (hud.width - text_width("Inventory", 30.0)) / 2.0,
            36.0,
            30.0,
        );
        let first = page_start(focus);
        let left = (hud.width - CELL * COLUMNS as f32) / 2.0;
        for i in first..(first + INVENTORY_PAGE).min(world::MATERIALS.len()) {
            let cell = i - first;
            let x = left + (cell % COLUMNS) as f32 * CELL;
            let y = INVENTORY_TOP + (cell / COLUMNS) as f32 * CELL;
            let color = if i == focus { 0x7e88_bfff } else { 0x3030_30ff };
            hud.rect(x, y, CELL - 2.0, CELL - 2.0, color);
            hud.block(world::MATERIALS[i].0, x + 6.0, y + 6.0, 30.0);
        }
        hud.label(name(world::MATERIALS[focus].0), 24.0, 358.0, 20.0);
        hud.label(help, hud.width - 24.0 - text_width(help, 16.0), 360.0, 16.0);
        hud.hotbar(hotbar);
    }

    fn render(&mut self, now: f32, [width, height]: [f32; 2]) {
        let playing = self.playing();
        let gpu = &mut self.gpu;
        let daylight = if self.night { NIGHT_DAYLIGHT } else { 1.0 };
        // Between the last two physics ticks, so the player moves smoothly
        let camera = if playing {
            self.player.prediction.view(&self.player.camera)
        } else {
            self.player.camera
        };
        let view = camera.view(width as u32, height as u32, self.stream.distance());
        let center = camera.chunk();
        let in_game = self.player.menu.is_none() && !self.player.inventory;
        // The title pages show the turning default world behind them
        let eye = camera.position.map(|v| v.floor() as i64);
        let eye_material = self.stream.block(eye);
        let clear = self.renderer.begin(daylight, eye_material);
        let mut background = Hud::begin(gpu, [width, height]);
        background.rect(
            0.0,
            0.0,
            width,
            height,
            u32::from_be_bytes([clear[0], clear[1], clear[2], 255]),
        );
        self.renderer.draw_sky(gpu, &view, eye_material, now);
        self.renderer
            .draw_world(gpu, &view, center, &self.stream.chunks);
        if playing {
            if in_game && let Some(hit) = self.player.target {
                self.renderer
                    .draw_selection(gpu, &view, center, hit.position, hit.material);
            }
            self.renderer
                .draw_players(gpu, &view, center, &self.player.others);
            self.renderer
                .draw_particles(gpu, &view, center, &self.particles);
            if in_game {
                self.renderer.draw_held(
                    gpu,
                    self.player.hotbar.material(),
                    1.0 - self.player.swing / SWING_DURATION,
                );
            }
        }
        let mut hud = Hud::begin(gpu, [width, height]);
        if in_game {
            for (name, [x, y]) in self.player.others.name_tags(&view, center) {
                hud.label(name, x - text_width(name, 16.0) / 2.0, y, 16.0);
            }
            hud.crosshair();
            let top = hud.hotbar(&self.player.hotbar);
            if let Some((material, shown)) = self.player.name_shown
                && now - shown < NAME_DURATION
            {
                let text = name(material);
                hud.label(
                    text,
                    (hud.width - text_width(text, 18.0)) / 2.0,
                    top - 30.0,
                    18.0,
                );
            }
            if self.player.camera.flying {
                hud.label("Flying", 12.0, 32.0, 16.0);
            }
        }
    }
    // Shared messages and global menus use the full screen.
    fn draw_overlay(&mut self, now: f32, size: [f32; 2]) {
        let show_stats = self.settings.game.show_stats && self.playing();
        let mut hud = Hud::begin(&mut self.gpu, size);
        if show_stats {
            let [x, y, z] = self.player.camera.position;
            hud.label(
                &format!(
                    "{} FPS - {x:.0}, {y:.0}, {z:.0} - {} chunks - distance {}",
                    self.fps,
                    self.stream.chunks.len(),
                    self.stream.distance()
                ),
                12.0,
                10.0,
                16.0,
            );
        }
        let recent = self
            .messages
            .iter()
            .filter(|(_, shown)| now - shown < CHAT_TIME);
        for (row, (message, _)) in recent.rev().enumerate() {
            let y = hud.height - 74.0 - row as f32 * 24.0;
            hud.rect(8.0, y, hud.width - 16.0, 24.0, 0x0000_00c0);
            hud.label(message, 14.0, y + 4.0, 16.0);
        }
        if self.global_menu() {
            self.draw_menu_overlay(size, true);
        }
    }

    fn draw_menu_overlay(&mut self, size: [f32; 2], global: bool) {
        let context = self.context();
        if context == Context::Play {
            return;
        }
        let pointer_size = self.gpu.size();
        let primary_pointer_size = self.gpu.primary_screen_size().unwrap_or(pointer_size);
        let mut hud = Hud::begin(&mut self.gpu, size);
        if self.player.inventory {
            let help = if self.player_index == 0 {
                P::INVENTORY_HELP
            } else {
                "A assign - Z/C slot - B/2 close"
            };
            Self::draw_inventory(&mut hud, self.player.focus, &self.player.hotbar, help);
        } else if let Some(menu) = &self.player.menu {
            let layout = Layout::new(menu, P::MENU, size, [0.0; 4]);
            menu.draw(
                &mut hud,
                &layout,
                size,
                menu.focused(&layout),
                self.settings.game,
            );
        }
        // Global menus show every connected Remote; local overlays show their own cursor.
        let players = if global {
            0..P::MAX_LOCAL_PLAYERS
        } else {
            self.player_index..self.player_index + 1
        };
        for player in players.rev() {
            if let Some(cursor) = self.controller.cursor_index(player)
                && let Some(pointer) = self.controller.read_player(player, context).pointer
            {
                let [x, y, angle] = pointer;
                let pointer_size = if player == 0 {
                    primary_pointer_size
                } else {
                    pointer_size
                };
                hud.cursor(
                    [
                        x * size[0] / pointer_size[0],
                        y * size[1] / pointer_size[1],
                        angle,
                    ],
                    cursor,
                );
            }
        }
        if (global || self.player_index == 0)
            && let Some([x, y]) = self.controller.mouse_pointer()
        {
            hud.mouse([
                x * size[0] / primary_pointer_size[0],
                y * size[1] / primary_pointer_size[1],
            ]);
        }
    }
}

/// The viewport of a local player, in fractions of the full screen.
/// Two players share horizontal halves; three and four use a two-by-two grid, five a three-by-two grid.
pub fn viewport(count: usize, index: usize) -> [f32; 4] {
    match count {
        1 => [0.0, 0.0, 1.0, 1.0],
        2 => [0.0, index as f32 * 0.5, 1.0, 0.5],
        3 | 4 => [(index % 2) as f32 * 0.5, (index / 2) as f32 * 0.5, 0.5, 0.5],
        _ => [
            (index % 3) as f32 / 3.0,
            (index / 3) as f32 * 0.5,
            1.0 / 3.0,
            0.5,
        ],
    }
}

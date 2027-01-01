/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Playing: looking around, editing blocks, the hotbar, the inventory and the physics ticks.

use super::{CELL, COLUMNS, Game, INVENTORY_TOP, ROWS, SWING_DURATION, page_start};
use crate::camera::Input;
use crate::client::hud;
use crate::client::input::{Button, Pad};
use crate::client::platform::{Controller, Gpu, Platform};
use crate::hotbar::Hotbar;
use crate::menu::Page;
use crate::protocol::{Controls, MAX_CHAT_LENGTH, Request};
use crate::raycast::raycast;
use crate::sound::{Movement, ground};
use crate::world;

const LOOK_SPEED: f32 = 2.6;
const REPEAT_DELAY: f32 = 0.3;
const REPEAT_INTERVAL: f32 = 0.2;
// Double tapping jump within this time toggles flying, like in Minecraft
const DOUBLE_TAP: f32 = 0.3;

// A held button that repeats its action, like holding a mouse button
#[derive(Default)]
pub(super) struct Repeat {
    pub(super) next: Option<f32>,
}

impl Repeat {
    fn update(&mut self, pad: &Pad, button: Button, now: f32) -> bool {
        if pad.pressed(button) {
            self.next = Some(now + REPEAT_DELAY);
            return true;
        }
        match self.next {
            Some(next) if pad.held(button) && now >= next => {
                self.next = Some(now + REPEAT_INTERVAL);
                true
            }
            Some(_) if !pad.held(button) => {
                self.next = None;
                false
            }
            _ => false,
        }
    }
}

impl<P: Platform> Game<P> {
    // Runs the player's physics ticks, ahead of the server, and the integrated server.
    pub(super) fn tick_player(&mut self, dt: f32) {
        let controls = Controls {
            // The player stands still while a menu is open, like the paused desktop game
            input: if self.player.menu.is_none() && !self.player.inventory {
                Input {
                    direction: self.player.pad.direction,
                    stick: self.player.pad.walk,
                    jump: self.player.pad.held(Button::Jump),
                    sneak: self.player.pad.held(Button::Sneak),
                    fast: self.player.pad.held(Button::Fast),
                }
            } else {
                Input::default()
            },
            yaw: self.player.camera.yaw,
            pitch: self.player.camera.pitch,
            auto_jump: self.settings.game.auto_jump,
        };
        let (stream, sounds) = (&mut self.stream, &mut self.sounds);
        let requests = self.player.prediction.tick(
            dt,
            &mut self.player.camera,
            controls,
            |p| stream.block(p),
            |before, after, block| {
                let ground = block(ground(after));
                sounds.movement(
                    &mut self.player.footsteps,
                    Movement::of(before),
                    after,
                    ground,
                );
            },
        );
        for request in requests {
            self.send(request);
        }
    }

    // Sends a chat message or a command to the server.
    pub(super) fn command(&mut self, command: &str) {
        self.send(Request::Chat(command.into()));
    }

    // Selects or fills hotbar slots, the server keeps the hotbar for the save.
    pub(super) fn set_hotbar(&mut self, hotbar: Hotbar) {
        if hotbar == self.player.hotbar {
            return;
        }
        if hotbar.material() != self.player.hotbar.material() {
            self.player.name_shown = Some((hotbar.material(), self.seconds()));
        }
        self.sounds.click();
        self.player.hotbar = hotbar;
        self.send(Request::Hotbar(hotbar));
    }

    pub(super) fn inventory(&mut self) {
        let (pad, count) = (self.player.pad, world::MATERIALS.len());
        if let Some(pointer) = self.player.moved_menu_pointer()
            && let Some(index) = self.inventory_cell(pointer)
        {
            self.player.focus = index;
        }
        for (button, step) in [
            (Button::Left, count - 1),
            (Button::Right, 1),
            (Button::Up, count - COLUMNS),
            (Button::Down, COLUMNS),
        ] {
            if pad.pressed(button) {
                self.player.menu_pointer.pointing = false;
                self.player.focus = (self.player.focus + step) % count;
            }
        }
        let mut hotbar = self.player.hotbar;
        if let Some(slot) = pad.hotbar {
            let hovered = pad
                .pointer
                .is_some_and(|[x, y, _]| self.inventory_cell([x, y]).is_some());
            if hovered {
                hotbar.assign(slot, world::MATERIALS[self.player.focus].0);
            } else {
                hotbar.selected = slot;
            }
        }
        if pad.scroll != 0 {
            self.player.focus = (self.player.focus as i64 - i64::from(pad.scroll) * COLUMNS as i64)
                .clamp(0, count as i64 - 1) as usize;
        }
        if pad.pressed(Button::Previous) {
            hotbar.cycle(1);
        }
        if pad.pressed(Button::Next) {
            hotbar.cycle(-1);
        }
        // Pressing on a hotbar slot selects it, elsewhere it fills the selected slot
        if pad.pressed(Button::Select) {
            match self.hotbar_slot(
                pad.pointer.filter(|_| self.player.menu_pointer.pointing),
                true,
            ) {
                Some(slot) => hotbar.selected = slot,
                None => hotbar.assign(hotbar.selected, world::MATERIALS[self.player.focus].0),
            }
        }
        self.set_hotbar(hotbar);
        if pad.pressed(Button::Back) {
            self.show(None);
        }
    }

    // The block of the inventory page under the pointer.
    fn inventory_cell(&self, [x, y]: [f32; 2]) -> Option<usize> {
        let left = (self.control_size()[0] - CELL * COLUMNS as f32) / 2.0;
        let bottom = INVENTORY_TOP + CELL * ROWS as f32;
        if x < left || x >= left + CELL * COLUMNS as f32 || !(INVENTORY_TOP..bottom).contains(&y) {
            return None;
        }
        let index = page_start(self.player.focus)
            + ((y - INVENTORY_TOP) / CELL) as usize * COLUMNS
            + ((x - left) / CELL) as usize;
        (index < world::MATERIALS.len()).then_some(index)
    }

    // Looks around, selects blocks and edits, the physics runs in tick_player.
    pub(super) fn play(&mut self, dt: f32, now: f32) {
        let pad = self.player.pad;
        if pad.pressed(Button::Chat) || pad.pressed(Button::Command) {
            let command = pad.pressed(Button::Command);
            let mut text = if command {
                String::from("/")
            } else {
                String::new()
            };
            // USB callbacks can deliver the shortcut and more text before the next frame.
            let shortcut = if command { &['/'][..] } else { &['t', 'T'][..] };
            if let Some((_, typed)) = self.controller.text().split_once(shortcut) {
                text.extend(typed.chars().take(MAX_CHAT_LENGTH - text.chars().count()));
            }
            self.show_text(Some(Page::Chat), text);
            return;
        }
        if pad.pressed(Button::Pick) {
            if let Some(hit) = self.player.target
                && let Some(material) = world::item_material(hit.material)
            {
                let mut hotbar = self.player.hotbar;
                hotbar.pick(material);
                self.set_hotbar(hotbar);
            }
            return;
        }
        if pad.pressed(Button::Inventory) {
            self.show(None);
            self.player.inventory = true;
            return;
        }
        if pad.pressed(Button::Tools) {
            self.show(Some(Page::Tools));
            return;
        }
        let turn = |value: f32| value * value.abs() * LOOK_SPEED * dt / 0.002;
        let [yaw, pitch] = pad.look;
        self.player.camera.look(
            f64::from(turn(yaw) + pad.mouse_motion[0]),
            f64::from(-turn(pitch) + pad.mouse_motion[1]),
        );
        if pad.pressed(Button::Jump) {
            if self
                .player
                .last_jump
                .is_some_and(|last| now - last < DOUBLE_TAP)
            {
                let flying = !self.player.camera.flying;
                self.send(Request::Chat(
                    if flying { "/fly on" } else { "/fly off" }.into(),
                ));
                // Predicted, the server's state confirms it
                self.player.camera.set_flying(flying);
                self.sounds.fly(flying);
                self.player.last_jump = None;
            } else {
                self.player.last_jump = Some(now);
            }
        }
        let mut hotbar = self.player.hotbar;
        if let Some(slot) = pad.hotbar {
            hotbar.selected = slot;
        }
        hotbar.cycle(i64::from(pad.scroll));
        if pad.pressed(Button::Previous) {
            hotbar.cycle(1);
        }
        if pad.pressed(Button::Next) {
            hotbar.cycle(-1);
        }
        if pad.pressed(Button::Tap)
            && let Some(slot) = self.hotbar_slot(pad.pointer, self.player_index == 0)
        {
            hotbar.selected = slot;
        }
        self.set_hotbar(hotbar);
        self.aim();
        if self.player.breaking.update(&pad, Button::Break, now) {
            self.edit(false);
        }
        if self.player.placing.update(&pad, Button::Place, now) {
            self.edit(true);
        }
    }
    // The hotbar slot under the pointer.
    pub(super) fn hotbar_slot(&self, pointer: Option<[f32; 3]>, primary: bool) -> Option<usize> {
        let [x, y, _] = pointer?;
        let size = if self.player.inventory {
            self.control_size()
        } else if primary {
            self.gpu
                .primary_screen_size()
                .unwrap_or_else(|| self.view_size())
        } else {
            self.view_size()
        };
        hud::hotbar_slot(size, [x, y])
    }

    fn aim(&mut self) {
        let direction = self.player.camera.direction();
        let stream = &mut self.stream;
        self.player.target = raycast(self.player.camera.position, direction, |position| {
            stream.block(position)
        });
    }
    fn edit(&mut self, place: bool) {
        self.player.swing = SWING_DURATION;
        let Some(hit) = self.player.target else {
            return;
        };
        let edit = if place {
            let stream = &mut self.stream;
            hit.place_edit(
                self.player.hotbar.material(),
                self.player.camera.position,
                |p| stream.block(p),
            )
        } else {
            hit.break_edit()
        };
        let Some(edit) = edit else {
            return;
        };
        let material = if place { edit.material } else { hit.material };
        self.send(Request::Edit(edit));
        self.sounds
            .block(&self.player.camera, edit.position, material, !place);
        if !place {
            self.particles.burst(hit.position, material);
        }
        self.aim();
    }
}

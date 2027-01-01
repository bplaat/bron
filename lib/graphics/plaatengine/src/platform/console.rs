/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The console host: the game fills the TV and runs until the console quits, the present of the
//! backend waits for the vertical blank between frames.

use web_time::Instant;

use crate::input::{Gamepad, GamepadAxis, GamepadButton, GamepadKind};
use crate::math::Vec2;
use crate::render::ActiveBackend;
use crate::renderer::Renderer;
use crate::{Audio, Config, Context, Game, Host, Storage};

#[cfg(target_os = "wii")]
mod wii;
#[cfg(target_os = "wiiu")]
mod wiiu;

#[cfg(target_os = "wii")]
use wii::System;
#[cfg(target_os = "wiiu")]
use wiiu::System;

/// The screen of the console, closing it quits the game.
#[derive(Default)]
pub(crate) struct Window {
    quit: bool,
    /// The rumble of each gamepad, which the system applies when it reads the pads.
    rumble: Vec<(u32, bool)>,
}

impl Window {
    #[allow(clippy::unused_self, reason = "the desktop window locks the pointer")]
    pub(crate) const fn set_pointer_lock(&mut self, _locked: bool) {}

    #[allow(clippy::unused_self, reason = "the desktop window locks the pointer")]
    pub(crate) const fn pointer_locked(&self) -> bool {
        false
    }

    #[allow(clippy::unused_self, reason = "the desktop window has a title")]
    pub(crate) const fn set_title(&mut self, _title: &str) {}

    pub(crate) const fn quit(&mut self) {
        self.quit = true;
    }

    /// The console's pads only rumble or not.
    pub(crate) fn set_rumble(&mut self, id: u32, low: f32, high: f32) {
        self.rumble.retain(|(pad, _)| *pad != id);
        self.rumble.push((id, low.max(high) > 0.0));
    }

    /// Whether a pad should rumble.
    fn rumbles(&self, id: u32) -> bool {
        self.rumble.iter().any(|&(pad, on)| pad == id && on)
    }
}

/// A pad with the buttons of a table held, the masks are the system's button bits.
fn pad(
    id: u32,
    name: &str,
    kind: GamepadKind,
    held: u32,
    buttons: &[(u32, GamepadButton)],
) -> Gamepad {
    let mut pad = Gamepad::new(id, name.to_string(), kind);
    for &(mask, button) in buttons {
        if held & mask != 0 {
            pad.set_down(button, true);
        }
    }
    pad
}

/// Moves the triggers of a pad with digital triggers, which the buttons hold.
fn digital_triggers(pad: &mut Gamepad) {
    for (axis, button) in [
        (GamepadAxis::LeftTrigger, GamepadButton::LeftTrigger),
        (GamepadAxis::RightTrigger, GamepadButton::RightTrigger),
    ] {
        pad.set_axis(axis, f32::from(u8::from(pad.down(button))));
    }
}

/// Moves a stick of a pad, from a stick of the system with up positive.
fn set_stick(pad: &mut Gamepad, right: bool, stick: Vec2) {
    let (x, y) = if right {
        (GamepadAxis::RightX, GamepadAxis::RightY)
    } else {
        (GamepadAxis::LeftX, GamepadAxis::LeftY)
    };
    pad.set_axis(x, stick.x);
    pad.set_axis(y, -stick.y);
}

/// Runs a game until the console or the game quits.
pub(crate) fn run<G: Game>(config: &Config) {
    let mut system = System::new();
    let backend = ActiveBackend::new().expect("Start the GPU");
    let size = system.size();
    let mut ctx = Context::new(
        config,
        Window::default(),
        size,
        [0.0; 4],
        Audio::new(),
        Storage::new(&config.app_id),
    );
    let game = G::init(&mut ctx);
    let mut host = Host::new(game, ctx, Renderer::new(backend), config.update_rate);
    let started = Instant::now();
    let mut last = 0.0;
    while system.running() && !host.ctx.window.quit {
        let now = started.elapsed().as_secs_f64();
        system.poll(
            &mut host.ctx.input,
            &host.ctx.window,
            size,
            (now - last) as f32,
        );
        last = now;
        host.follow_pointer();
        host.frame(now);
    }
    system.finish(host.ctx.window.quit);
    drop(host);
}

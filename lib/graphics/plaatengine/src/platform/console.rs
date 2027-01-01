/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The console host: the game fills the TV and runs until the console quits, the present of the
//! backend waits for the vertical blank between frames.

use web_time::Instant;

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
        system.poll(&mut host.ctx.input, size, (now - last) as f32);
        last = now;
        host.follow_pointer();
        host.frame(now);
    }
    system.finish(host.ctx.window.quit);
    drop(host);
}

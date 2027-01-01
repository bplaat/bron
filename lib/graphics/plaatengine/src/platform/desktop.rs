/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The bwindow host: a window with its events, on every platform with a window system.

use web_time::Instant;

use crate::math::vec2;
use crate::render::{ActiveBackend, Backend};
use crate::renderer::Renderer;
use crate::ui::Pointer;
use crate::{Audio, Config, Context, Game, Host, Storage};

/// The window of the game, none when it runs headless, and the gamepads.
pub(crate) struct Window(Option<bwindow::Window>, crate::gamepad::Gamepads);

impl Window {
    /// No window, for running headless.
    #[cfg(not(target_vendor = "winxp"))]
    pub(crate) const fn headless() -> Self {
        Self(None, crate::gamepad::Gamepads::new())
    }

    pub(crate) fn set_rumble(&mut self, id: u32, low: f32, high: f32) {
        self.1.set_rumble(id, low, high);
    }

    pub(crate) fn set_pointer_lock(&mut self, locked: bool) {
        let Some(window) = &mut self.0 else {
            return;
        };
        if locked {
            // Browsers only lock after a user gesture, the next click tries again
            let _ = window.request_pointer_lock();
        } else {
            window.exit_pointer_lock();
        }
    }

    pub(crate) fn pointer_locked(&self) -> bool {
        self.0.as_ref().is_some_and(bwindow::Window::pointer_locked)
    }

    pub(crate) fn set_title(&mut self, title: &str) {
        if let Some(window) = &mut self.0 {
            window.set_title(title);
        }
    }

    pub(crate) fn quit(&mut self) {
        if let Some(window) = &mut self.0 {
            window.close();
        }
    }

    fn request_frame(&self) {
        if let Some(window) = &self.0 {
            window.request_animation_frame();
        }
    }
}

impl<G: Game> Host<G> {
    fn event(&mut self, event: bwindow::WindowEvent, started: Instant) {
        use bwindow::WindowEvent;
        if self.ctx.input.handle(&event) {
            self.follow_pointer();
            if let WindowEvent::KeyDown(key) = &event
                && key.code == Some(bwindow::KeyCode::F3)
                && !key.repeat
            {
                self.debug = !self.debug;
            }
            return;
        }
        match event {
            WindowEvent::RedrawRequested => {
                let now = started.elapsed().as_secs_f64();
                // The gamepads only play a focused game, like the keyboard
                let gamepads = &mut self.ctx.window.1;
                gamepads.poll();
                let pads = if self.ctx.focused {
                    gamepads.pads().to_vec()
                } else {
                    Vec::new()
                };
                let dt = ((now - self.last) as f32).clamp(0.0, 0.25);
                self.ctx.input.set_gamepads(&pads, dt);
                self.follow_pointer();
                self.frame(now);
                self.ctx.window.request_frame();
            }
            WindowEvent::Resize(size) => {
                self.ctx.size = vec2(size.width, size.height);
                self.renderer.backend.resize();
                self.ctx.window.request_frame();
            }
            WindowEvent::ScaleFactorChanged(_) => {
                self.renderer.backend.resize();
                self.ctx.window.request_frame();
            }
            WindowEvent::SafeAreaChanged(insets) => {
                self.ctx.insets = [insets.top, insets.right, insets.bottom, insets.left];
            }
            WindowEvent::Focus | WindowEvent::Blur => {
                let focused = matches!(event, WindowEvent::Focus);
                self.ctx.focused = focused;
                self.ctx.audio.set_paused(!focused);
                if !focused {
                    self.ctx.input.release_all();
                    self.pointer = Pointer::default();
                }
                self.game.focus_changed(&mut self.ctx, focused);
                self.ctx.window.request_frame();
            }
            _ => {}
        }
    }
}

/// Opens the window and runs a game until it is closed.
pub(crate) fn run<G: Game>(config: &Config) {
    // The app id like nl.bplaat.frogger is the qualifier, organization and application
    let mut parts = config.app_id.splitn(3, '.');
    let (qualifier, organization, application) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let event_loop = bwindow::EventLoopBuilder::new()
        .app_id(qualifier, organization, application)
        .build();
    let mut builder = bwindow::WindowBuilder::new()
        .title(&config.title)
        .size(bwindow::LogicalSize::new(config.size.x, config.size.y))
        .background_color(u32::from_be_bytes([
            0,
            config.background.r,
            config.background.g,
            config.background.b,
        ]))
        .center()
        .remember_window_state();
    if let Some(min) = config.min_size {
        builder = builder.min_size(bwindow::LogicalSize::new(min.x, min.y));
    }
    #[cfg(target_os = "android")]
    if config.light_system_bars {
        builder = builder.android_system_bar_icons(bwindow::AndroidSystemBarIcons::Light);
    }
    let window = builder.build();
    let backend = ActiveBackend::new(window.attach_content().expect("Attach graphics surface"));
    let size = window.size();
    let insets = window.safe_area();
    let window_id = window.id();
    let mut ctx = Context::new(
        config,
        Window(Some(window), crate::gamepad::Gamepads::new()),
        vec2(size.width, size.height),
        [insets.top, insets.right, insets.bottom, insets.left],
        Audio::new(),
        Storage::new(&config.app_id),
    );
    let game = G::init(&mut ctx);
    ctx.window.request_frame();
    let mut host = Host::new(game, ctx, Renderer::new(backend), config.update_rate);
    let started = Instant::now();
    event_loop.run(move |event| {
        if let bwindow::Event::Window(id, event) = event
            && id == window_id
        {
            host.event(event, started);
        }
    });
}

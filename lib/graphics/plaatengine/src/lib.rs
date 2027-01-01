/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

mod asset;
mod audio;
#[cfg(feature = "cook")]
pub mod build;
mod draw2d;
mod font;
mod format;
mod gamepad;
mod geometry;
mod input;
mod material;
pub mod math;
pub mod pixel_font;
mod platform;
mod render;
mod renderer;
mod scene;
mod shader;
mod storage;
mod terrain;
#[cfg(not(any(target_vendor = "winxp", console)))]
pub mod testing;
mod ui;

pub use crate::asset::{AssetError, AssetSource, Assets, Model};
pub use crate::audio::{Audio, Play, Sound, Voice, WavError};
pub use crate::draw2d::{Draw2d, Mark};
pub use crate::format::{Collision, Marker, Prop, Props};
pub use crate::geometry::Geometry;
pub use crate::input::{
    Gamepad, GamepadAxis, GamepadButton, GamepadKind, Input, InputDevice, KeyCode, MouseButton,
    PIXELS_PER_LINE,
};
pub use crate::material::{AlphaMode, Material, Texture};
use crate::math::{Color, Vec2, vec2};
use crate::platform::Window;
use crate::render::Backend;
pub use crate::render::{Fog, MAX_LIGHTS, Rect, Vertex};
pub use crate::renderer::RenderStats;
use crate::renderer::Renderer;
pub use crate::scene::{Camera, Node, NodeId, NodeKind, Projection, Scene, SceneLight};
pub use crate::shader::{
    CUSTOM_UNIFORMS_OFFSET, CustomShader, ENGINE_UNIFORMS_WGSL, ENGINE_VERTEX_WGSL, Shader,
    StorageBuffer, TextureArray, VertexFormat, VertexLayout,
};
pub use crate::storage::{Storage, Value};
pub use crate::terrain::Terrain;
pub use crate::ui::{Anchor, Theme, Ui};

/// What the macros of the crate use.
#[doc(hidden)]
pub mod __private {
    #[cfg(webgpu)]
    pub use bwebgpu;
}
use crate::ui::{Pointer, UiState};

/// A game: its state and what it does every update and frame.
pub trait Game: Sized + 'static {
    /// Creates the game, once the window and the audio are ready.
    fn init(ctx: &mut Context) -> Self;

    /// Moves the game a fixed time step of `dt` seconds forward.
    fn update(&mut self, ctx: &mut Context, dt: f32);

    /// Draws a frame.
    fn render(&mut self, ctx: &mut Context, frame: &mut Frame<'_>);

    /// The window gained or lost focus, a good moment to pause.
    fn focus_changed(&mut self, _ctx: &mut Context, _focused: bool) {}
}

/// How the game window starts.
#[derive(Clone)]
pub struct Config {
    #[cfg_attr(console, allow(dead_code, reason = "console screens have no title"))]
    title: String,
    size: Vec2,
    app_id: String,
    background: Color,
    update_rate: f32,
    min_size: Option<Vec2>,
    light_system_bars: bool,
    assets: Option<AssetSource>,
}

impl Config {
    /// A config with a window title, an 960x720 window and 60 updates per second.
    pub fn new(title: impl Into<String>) -> Self {
        let title = title.into();
        let id: String = title
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Self {
            app_id: format!(
                "nl.bplaat.plaatengine.{}",
                if id.is_empty() { "game" } else { &id }
            ),
            title,
            size: vec2(960.0, 720.0),
            background: Color::BLACK,
            update_rate: 60.0,
            min_size: None,
            light_system_bars: false,
            assets: None,
        }
    }

    /// The cooked assets, embedded with cargo-bundle-assets:
    ///
    /// ```ignore
    /// #[derive(cargo_bundle_assets::Assets)]
    /// #[folder = "$OUT_DIR/assets"]
    /// struct Assets;
    ///
    /// Config::new("Frogger 3D").assets::<Assets>()
    /// ```
    pub fn assets<A: cargo_bundle_assets::RustEmbed>(mut self) -> Self {
        self.assets = Some(std::rc::Rc::new(|path| A::get(path).map(|file| file.data)));
        self
    }

    /// The cooked assets, read by a function.
    pub fn assets_from(mut self, source: AssetSource) -> Self {
        self.assets = Some(source);
        self
    }

    pub(crate) fn create_assets(&self) -> Assets {
        self.assets
            .clone()
            .map(Assets::from_source)
            .unwrap_or_default()
    }

    /// The window size in logical pixels.
    pub const fn size(mut self, width: f32, height: f32) -> Self {
        self.size = vec2(width, height);
        self
    }

    /// The smallest window size in logical pixels.
    pub const fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min_size = Some(vec2(width, height));
        self
    }

    /// Light system bar icons on Android, for games that draw dark content beneath them.
    pub const fn light_system_bars(mut self) -> Self {
        self.light_system_bars = true;
        self
    }

    /// The reverse DNS id the storage and the window state are saved under, like `nl.bplaat.frogger`.
    pub fn app_id(mut self, app_id: impl Into<String>) -> Self {
        self.app_id = app_id.into();
        self
    }

    /// The window color before the first frame.
    pub const fn background(mut self, color: Color) -> Self {
        self.background = color;
        self
    }

    /// The fixed updates per second.
    pub const fn update_rate(mut self, rate: f32) -> Self {
        self.update_rate = rate;
        self
    }
}

/// The time of the game.
#[derive(Clone, Copy, Debug, Default)]
pub struct Time {
    /// The seconds since the game started.
    pub elapsed: f64,
    /// The seconds since the last frame.
    pub frame_delta: f32,
    /// How far the next fixed update is, from 0 to 1, to smooth movement between updates.
    pub alpha: f32,
    /// The frames per second.
    pub fps: u32,
}

/// What the game gets from the platform: input, audio, storage, time and the window.
pub struct Context {
    /// The keyboard, mouse and touch input.
    pub input: Input,
    /// The sound output.
    pub audio: Audio,
    /// The saved settings.
    pub storage: Storage,
    /// The cooked assets.
    pub assets: Assets,
    /// The time.
    pub time: Time,
    window: Window,
    size: Vec2,
    insets: [f32; 4],
    focused: bool,
    pointer_over_ui: bool,
}

impl Context {
    pub(crate) fn new(
        config: &Config,
        window: Window,
        size: Vec2,
        insets: [f32; 4],
        audio: Audio,
        storage: Storage,
    ) -> Self {
        Self {
            input: Input::default(),
            audio,
            storage,
            assets: config.create_assets(),
            time: Time::default(),
            window,
            size,
            insets,
            focused: true,
            pointer_over_ui: false,
        }
    }

    /// The window size in logical pixels.
    pub const fn size(&self) -> Vec2 {
        self.size
    }

    /// The safe area insets in logical pixels as top, right, bottom and left, the parts of the
    /// window behind notches and system bars.
    pub const fn safe_area(&self) -> [f32; 4] {
        self.insets
    }

    /// Whether the window has focus.
    pub const fn focused(&self) -> bool {
        self.focused
    }

    /// Whether the pointer was over a UI panel or widget last frame, so clicks are for the UI
    /// and not for the world.
    pub const fn pointer_over_ui(&self) -> bool {
        self.pointer_over_ui
    }

    /// Locks and hides the mouse pointer for first person controls, or lets it go.
    #[cfg_attr(
        console,
        allow(clippy::missing_const_for_fn, reason = "desktop windows aren't const")
    )]
    pub fn set_pointer_lock(&mut self, locked: bool) {
        self.window.set_pointer_lock(locked);
    }

    /// Whether the mouse pointer is locked.
    #[cfg_attr(
        console,
        allow(clippy::missing_const_for_fn, reason = "desktop windows aren't const")
    )]
    pub fn pointer_locked(&self) -> bool {
        self.window.pointer_locked()
    }

    /// Changes the window title.
    #[cfg_attr(
        console,
        allow(clippy::missing_const_for_fn, reason = "desktop windows aren't const")
    )]
    pub fn set_title(&mut self, title: &str) {
        self.window.set_title(title);
    }

    /// Closes the game.
    #[cfg_attr(
        console,
        allow(clippy::missing_const_for_fn, reason = "desktop windows aren't const")
    )]
    pub fn quit(&mut self) {
        self.window.quit();
    }

    /// Rumbles a gamepad of [`Input::gamepads`] with the strength of its low and high frequency
    /// motors from 0 to 1, zero stops it. Gamepads without rumble ignore it.
    pub fn set_rumble(&mut self, gamepad: u32, low: f32, high: f32) {
        self.window.set_rumble(gamepad, low, high);
    }
}

/// The drawing of one frame: scenes first, then the 2D layer and the UI over them.
pub struct Frame<'a> {
    renderer: &'a mut Renderer,
    draw: &'a mut Draw2d,
    ui: &'a mut UiState,
    pointer: Pointer,
    size: Vec2,
    scale: f32,
    insets: [f32; 4],
}

impl Frame<'_> {
    /// Draws a scene from a camera over the whole window.
    pub fn scene(&mut self, scene: &mut Scene, camera: NodeId) {
        let (width, height) = self.renderer.size();
        self.renderer.render(
            scene,
            camera,
            Rect {
                x: 0.0,
                y: 0.0,
                width: width as f32,
                height: height as f32,
            },
        );
    }

    /// Draws a scene from a camera into a rectangle in logical pixels, for split screens and
    /// editor viewports.
    pub fn scene_in(&mut self, scene: &mut Scene, camera: NodeId, rect: Rect) {
        let s = self.scale;
        self.renderer.render(
            scene,
            camera,
            Rect {
                x: rect.x * s,
                y: rect.y * s,
                width: rect.width * s,
                height: rect.height * s,
            },
        );
    }

    /// The 2D layer in logical pixels.
    pub const fn draw(&mut self) -> &mut Draw2d {
        self.draw
    }

    /// Calls the widgets of a closure.
    pub fn ui<R>(&mut self, f: impl FnOnce(&mut Ui<'_>) -> R) -> R {
        let mut ui = Ui::new(self.draw, self.ui, self.pointer, self.size, self.insets);
        f(&mut ui)
    }

    /// The window size in logical pixels.
    pub const fn size(&self) -> Vec2 {
        self.size
    }

    /// The draws of the frame so far.
    pub const fn stats(&self) -> RenderStats {
        self.renderer.stats
    }
}

struct FrameRate {
    start: f64,
    frames: u32,
}

struct Host<G: Game> {
    game: G,
    ctx: Context,
    renderer: Renderer,
    draw: Draw2d,
    ui: UiState,
    pointer: Pointer,
    step: f32,
    accumulator: f32,
    last: f64,
    frame_rate: FrameRate,
    debug: bool,
}

impl<G: Game> Host<G> {
    fn scale(&self) -> f32 {
        let (width, _) = self.renderer.size();
        if self.ctx.size.x > 0.0 {
            width as f32 / self.ctx.size.x
        } else {
            1.0
        }
    }

    fn new(game: G, ctx: Context, renderer: Renderer, update_rate: f32) -> Self {
        Self {
            game,
            ctx,
            renderer,
            draw: Draw2d::new(),
            ui: UiState::default(),
            pointer: Pointer::default(),
            step: 1.0 / update_rate.max(1.0),
            accumulator: 0.0,
            last: 0.0,
            frame_rate: FrameRate {
                start: 0.0,
                frames: 0,
            },
            debug: false,
        }
    }

    /// Runs the updates until a time in seconds since the start and draws a frame.
    fn frame(&mut self, now: f64) {
        // Run the fixed updates that fit in the passed time
        let delta = ((now - self.last) as f32).min(0.25);
        self.last = now;
        self.ctx.time.elapsed = now;
        self.ctx.time.frame_delta = delta;
        self.accumulator += delta;
        while self.accumulator >= self.step {
            self.game.update(&mut self.ctx, self.step);
            self.ctx.input.end_update();
            self.accumulator -= self.step;
        }
        self.ctx.time.alpha = self.accumulator / self.step;
        self.frame_rate.frames += 1;
        if now - self.frame_rate.start >= 1.0 {
            self.ctx.time.fps =
                (f64::from(self.frame_rate.frames) / (now - self.frame_rate.start)).round() as u32;
            self.frame_rate = FrameRate {
                start: now,
                frames: 0,
            };
        }

        // Draw the frame
        if !self.renderer.begin() {
            return;
        }
        let scale = self.scale();
        self.draw.begin(scale);
        self.ui.begin_frame();
        let mut frame = Frame {
            renderer: &mut self.renderer,
            draw: &mut self.draw,
            ui: &mut self.ui,
            pointer: self.pointer,
            size: self.ctx.size,
            scale,
            insets: self.ctx.insets,
        };
        self.game.render(&mut self.ctx, &mut frame);
        if self.debug {
            let stats = frame.renderer.stats;
            let text = format!(
                "{} fps  {} draws  {} instances",
                self.ctx.time.fps, stats.draws, stats.instances
            );
            let width = frame.draw.text_width(&text, 14.0);
            let [top, _, _, left] = self.ctx.insets;
            frame.draw.rect(
                left + 4.0,
                top + 4.0,
                width + 12.0,
                24.0,
                Color::rgba(0, 0, 0, 160),
            );
            frame
                .draw
                .text(&text, left + 10.0, top + 8.0, 14.0, Color::WHITE);
        }
        if self.ctx.input.cursor()
            && let Some(pointer) = self.pointer.position
        {
            cursor(&mut self.draw, pointer, self.pointer.down);
        }
        self.draw.flush(&mut self.renderer, self.ctx.size);
        self.renderer.backend.present();
        self.ui.end_frame(self.pointer);
        self.ctx.pointer_over_ui = self.ui.hovered;
        self.pointer.pressed = false;
        self.pointer.released = false;
    }

    /// Moves the UI pointer to the input's pointer and left button.
    fn follow_pointer(&mut self) {
        self.pointer.position = self.ctx.input.pointer();
        let down = self.ctx.input.button_down(MouseButton::Left);
        self.pointer.pressed |= down && !self.pointer.down;
        self.pointer.released |= !down && self.pointer.down;
        self.pointer.down = down;
    }
}

/// Opens the window and runs a game until it is closed.
pub fn run<G: Game>(config: Config) {
    platform::run::<G>(&config);
}

/// Makes the entry point of a game lib crate: a `pub fn main()` that runs the game, which the
/// `plaatengine::main!` program of the crate calls, and a `pub fn config()` with its config.
///
/// ```ignore
/// plaatengine::game!(Frogger, Config::new("Frogger 3D"));
/// ```
#[macro_export]
macro_rules! game {
    ($game:ty, $config:expr) => {
        /// The config the game runs with, also for its tests.
        pub fn config() -> $crate::Config {
            $config
        }

        /// Runs the game until its window closes.
        pub fn main() {
            $crate::run::<$game>(config());
        }
    };
}

/// The one line program of a game crate, that runs the game of its lib crate on every platform.
///
/// ```ignore
/// plaatengine::main!(frogger);
/// ```
#[macro_export]
macro_rules! main {
    ($krate:ident) => {
        fn main() {
            $krate::main();
        }
    };
}

/// Draws an arrow at the pointer of a pad that points at the screen, it darkens while it clicks.
fn cursor(draw: &mut Draw2d, tip: Vec2, down: bool) {
    let [left, right] = [vec2(0.0, 26.0), vec2(18.0, 18.0)].map(|edge| tip + edge);
    let fill = if down {
        Color::rgb(200, 200, 200)
    } else {
        Color::WHITE
    };
    // A fan of lines from the tip fills the arrow, the outline goes over its edges
    for step in 0..=16 {
        draw.line(tip, left.lerp(right, step as f32 / 16.0), 2.0, fill);
    }
    for (from, to) in [(tip, left), (left, right), (right, tip)] {
        draw.line(from, to, 2.5, Color::rgba(0, 0, 0, 220));
    }
}

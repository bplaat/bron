// Copyright (c) 2026 Bastiaan van der Plaat
// SPDX-License-Identifier: MIT

#![doc = include_str!("../README.md")]

mod controls;
mod game;
mod scene;
mod sound;

use std::collections::HashMap;

use game::{Game, State};
use plaatengine::math::{Color, Mat4, Vec2, Vec3, vec3};
use plaatengine::{
    AlphaMode, Camera, Config, Context, Frame, GamepadButton, GamepadKind, Geometry, InputDevice,
    KeyCode, Material, MouseButton, Node, NodeId, NodeKind, SceneLight,
};
use scene::Controls;
use web_time::{SystemTime, UNIX_EPOCH};

const BACKGROUND: u32 = 0xc7dfb5;

/// The keys that hop, they repeat while held.
const MOVES: [(KeyCode, (i32, i32)); 8] = [
    (KeyCode::ArrowUp, (0, 1)),
    (KeyCode::KeyW, (0, 1)),
    (KeyCode::ArrowDown, (0, -1)),
    (KeyCode::KeyS, (0, -1)),
    (KeyCode::ArrowLeft, (-1, 0)),
    (KeyCode::KeyA, (-1, 0)),
    (KeyCode::ArrowRight, (1, 0)),
    (KeyCode::KeyD, (1, 0)),
];

/// The D-pad hops, it repeats while held.
const PAD_MOVES: [(GamepadButton, (i32, i32)); 4] = [
    (GamepadButton::DpadUp, (0, 1)),
    (GamepadButton::DpadDown, (0, -1)),
    (GamepadButton::DpadLeft, (-1, 0)),
    (GamepadButton::DpadRight, (1, 0)),
];

/// How far the stick tilts before it hops.
const STICK_HOP: f32 = 0.6;

fn activate(game: &mut Game) {
    match game.state {
        State::Ready => game.start(),
        State::Dead => game.restart(),
        State::Paused => game.toggle_pause(),
        State::Playing => game.move_by(0, 1),
        State::Dying => {}
    }
}

/// Whether the position is on the top bar button that ends `right` units from the edge
fn on_button(position: Vec2, size: Vec2, top: f32, right: f32) -> bool {
    let unit = (size.x / 400.0).clamp(0.75, 1.5);
    position.x >= size.x - (right + 32.0) * unit
        && position.x <= size.x - right * unit
        && position.y >= top + 12.0 * unit
        && position.y <= top + 62.0 * unit
}

fn press(game: &mut Game, position: Vec2, size: Vec2, top: f32) {
    if on_button(position, size, top, 12.0) {
        game.muted = !game.muted;
        return;
    }
    if game.state != State::Playing {
        activate(game);
        return;
    }
    if on_button(position, size, top, 50.0) {
        game.toggle_pause();
        return;
    }
    game.move_by(0, 1);
}

fn gesture(game: &mut Game, start: Vec2, end: Vec2, size: Vec2, top: f32) {
    if game.state == State::Playing
        && let Some((dx, dy)) = controls::swipe(start, end)
    {
        game.move_by(dx, dy);
    } else {
        press(game, end, size, top);
    }
}

/// The Frogger game on plaatengine.
pub struct Frogger {
    game: Game,
    sounds: sound::Sounds,
    world: plaatengine::Scene,
    camera: NodeId,
    cube: Geometry,
    /// An instanced cube node for every block color.
    batches: HashMap<Color, NodeId>,
    controls: Controls,
    /// What the player used last, the controls change when it does.
    device: InputDevice,
    /// The direction the stick hopped in, it hops again after it comes back.
    stick: Option<(i32, i32)>,
    press: Option<Vec2>,
    scroll: controls::Scroll,
    saved_best: i32,
    saved_muted: bool,
}

impl Frogger {
    fn handle_input(&mut self, ctx: &mut Context) {
        let input = &ctx.input;
        let game = &mut self.game;
        if input.key_pressed(KeyCode::Space) || input.key_pressed(KeyCode::Enter) {
            activate(game);
        }
        if input.key_pressed(KeyCode::KeyP) || input.key_pressed(KeyCode::Escape) {
            game.toggle_pause();
        }
        if input.key_pressed(KeyCode::KeyM) {
            game.muted = !game.muted;
        }
        if input.key_pressed(KeyCode::KeyR) && game.state != State::Dying {
            game.restart();
        }
        for (key, (dx, dy)) in MOVES {
            if input.key_typed(key) {
                game.start();
                game.move_by(dx, dy);
            }
        }

        // The gamepads, with A where the pad in use has it
        if input.gamepad_pressed(input.accept_button()) {
            activate(game);
        }
        if input.gamepad_pressed(GamepadButton::Start) {
            game.toggle_pause();
        }
        if input.gamepad_pressed(GamepadButton::Back) {
            game.muted = !game.muted;
        }
        for (button, (dx, dy)) in PAD_MOVES {
            if input.gamepad_typed(button) {
                game.start();
                game.move_by(dx, dy);
            }
        }
        let stick = input.stick();
        let direction = (stick.length() >= STICK_HOP).then(|| {
            if stick.x.abs() > stick.y.abs() {
                (stick.x.signum() as i32, 0)
            } else {
                (0, -stick.y.signum() as i32)
            }
        });
        if let Some((dx, dy)) = direction
            && self.stick != direction
        {
            game.start();
            game.move_by(dx, dy);
        }
        self.stick = direction;

        // The hints follow what was used last
        if input.device() != self.device {
            self.device = input.device();
            self.controls = match self.device {
                InputDevice::Keyboard | InputDevice::Mouse => Controls::Keyboard,
                InputDevice::Touch => Controls::Touch,
                InputDevice::Gamepad => Controls::Pad(input.gamepad_kind()),
            };
        }
        if let Controls::Pad(kind) = &mut self.controls {
            *kind = input.gamepad_kind();
        }

        // Taps, clicks, swipes and the Wii Remote's pointer
        match input.pointer() {
            Some(pointer) if input.button_pressed(MouseButton::Left) => self.press = Some(pointer),
            Some(pointer) if input.button_released(MouseButton::Left) => {
                if let Some(start) = self.press.take() {
                    gesture(game, start, pointer, ctx.size(), ctx.safe_area()[0]);
                }
            }
            Some(_) => {}
            None => self.press = None,
        }

        // Each trackpad gesture makes one hop
        let wheel = input.wheel();
        if wheel != Vec2::ZERO {
            if game.state == State::Playing {
                if let Some((dx, dy)) =
                    self.scroll
                        .update(wheel, input.precise_wheel(), ctx.time.elapsed)
                {
                    game.move_by(dx, dy);
                }
            } else {
                self.scroll = controls::Scroll::default();
            }
        }
    }

    /// Sets the instances of the cube batches to the blocks of a frame, batches of colors that
    /// are gone are removed.
    fn update_batches(&mut self, blocks: &[scene::Block]) {
        let mut frame: HashMap<Color, Vec<Mat4>> = HashMap::new();
        for block in blocks {
            frame
                .entry(block.color)
                .or_default()
                .push(block.transform());
        }
        self.batches.retain(|color, node| {
            let keep = frame.contains_key(color);
            if !keep {
                self.world.remove(*node);
            }
            keep
        });
        for (color, transforms) in frame {
            let node = *self.batches.entry(color).or_insert_with(|| {
                let material = Material::lambert().with_color(color);
                let material = if color.a < 255 {
                    material.with_alpha(AlphaMode::Blend)
                } else {
                    material
                };
                self.world.add(
                    None,
                    Node::instanced(self.cube.clone(), material, Vec::new()),
                )
            });
            if let NodeKind::Instanced { instances, .. } = &mut self.world.node_mut(node).kind {
                *instances = transforms;
            }
        }
    }
}

impl plaatengine::Game for Frogger {
    fn init(ctx: &mut Context) -> Self {
        let best = ctx
            .storage
            .get_i64("best_score")
            .map_or(0, |score| score.clamp(0, i64::from(i32::MAX)) as i32);
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u32;
        let mut game = Game::new(best, seed);
        game.muted = ctx.storage.get_bool("muted").unwrap_or(false);
        ctx.audio.set_muted(game.muted);

        // The faces of the blocks are shaded like the voxel look: the tops full, the fronts a
        // bit darker and the sides darkest, by the ambient light and one light from above and
        // in front
        let mut world = plaatengine::Scene::new();
        world.background = Color::hex(BACKGROUND);
        world.ambient = Color::WHITE;
        world.ambient_intensity = 0.349;
        let towards = vec3(0.0, 0.651, 0.151);
        world.add(
            None,
            Node::light(SceneLight::directional(Color::WHITE, towards.length()))
                .looking_at(-towards.normalize()),
        );
        let camera = world.add(None, Node::camera(Camera::custom(Mat4::IDENTITY)));
        Self {
            saved_best: best,
            saved_muted: game.muted,
            game,
            sounds: sound::Sounds::new(),
            world,
            camera,
            cube: Geometry::cube(Vec3::ONE),
            batches: HashMap::new(),
            controls: if cfg!(any(target_os = "ios", target_os = "android")) {
                Controls::Touch
            } else if cfg!(target_os = "wii") {
                Controls::Pad(GamepadKind::WiiRemote)
            } else if cfg!(target_os = "wiiu") {
                Controls::Pad(GamepadKind::WiiUGamePad)
            } else {
                Controls::Keyboard
            },
            device: ctx.input.device(),
            stick: None,
            press: None,
            scroll: controls::Scroll::default(),
        }
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        self.handle_input(ctx);
        self.game.update(dt);
        if self.saved_muted != self.game.muted {
            ctx.audio.set_muted(self.game.muted);
            ctx.storage.set("muted", self.game.muted);
            self.saved_muted = self.game.muted;
        }
        for cue in self.game.cues.drain(..) {
            self.sounds.play(&ctx.audio, cue);
        }
        if self.saved_best != self.game.best {
            ctx.storage.set("best_score", i64::from(self.game.best));
            self.saved_best = self.game.best;
        }
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame<'_>) {
        let size = ctx.size();
        if size.x <= 0.0 || size.y <= 0.0 {
            return;
        }
        let scene = scene::Scene::new(size.x, size.y, &self.game, ctx.safe_area(), self.controls);
        self.world.node_mut(self.camera).kind = NodeKind::Camera(Camera::custom(scene.matrix()));
        self.update_batches(&scene.blocks);
        frame.scene(&mut self.world, self.camera);
        let draw = frame.draw();
        for rect in &scene.rects {
            draw.rect(rect.x, rect.y, rect.width, rect.height, rect.color);
        }
    }

    fn focus_changed(&mut self, _ctx: &mut Context, focused: bool) {
        if !focused {
            if self.game.state == State::Playing {
                self.game.toggle_pause();
            }
            self.press = None;
            self.scroll = controls::Scroll::default();
        }
    }
}

plaatengine::game!(
    Frogger,
    Config::new("Frogger")
        .app_id("nl.bplaat.frogger")
        .size(640.0, 820.0)
        .min_size(320.0, 480.0)
        .background(Color::hex(BACKGROUND))
        .light_system_bars()
);

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_frame_shows_the_world_and_the_onboarding() {
        let snapshot = plaatengine::testing::render::<Frogger>(&config(), 2, 320, 410);
        if let Some(path) = std::env::var_os("PLAATENGINE_SNAPSHOT") {
            std::fs::write(path, snapshot.to_png()).expect("Write snapshot");
        }
        // The cream dialog in the middle and grass or road around it
        let dialog = snapshot.pixel(160, 205);
        assert_eq!(dialog, Color::hex(0xfff8df));
        let corner = snapshot.pixel(4, 405);
        assert_ne!(corner, dialog);
    }

    #[test]
    fn keys_start_and_hop_the_frog() {
        let mut ctx = plaatengine::testing::context(&config(), 640.0, 820.0);
        let mut frogger = <Frogger as plaatengine::Game>::init(&mut ctx);
        frogger.game.start();
        frogger.game.move_by(0, 1);
        for _ in 0..30 {
            plaatengine::Game::update(&mut frogger, &mut ctx, 1.0 / 60.0);
        }
        assert_eq!(frogger.game.row, 1);
        assert!(frogger.game.state == State::Playing);
    }
}

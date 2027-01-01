/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A lit crate on a grass plane in a ring of pillars, with an orbiting point light, fog and a
//! HUD made with plaatengine. Click the crate to make it jump.

use std::f32::consts::TAU;

use plaatengine::math::{Color, Mat4, Quat, Vec2, Vec3, vec3};
use plaatengine::{
    AlphaMode, Anchor, Camera, Config, Context, Fog, Frame, Game, Geometry, KeyCode, Material,
    MouseButton, Node, NodeId, Scene, SceneLight, Sound, Texture,
};

const PILLARS: usize = 12;

/// The demo game.
pub struct Demo {
    scene: Scene,
    crate_node: NodeId,
    light: NodeId,
    camera: NodeId,
    spin: bool,
    speed: f32,
    fog: bool,
    jump: f32,
    angle: f32,
    jump_sound: Sound,
    click_sound: Sound,
}

impl Game for Demo {
    fn init(ctx: &mut Context) -> Self {
        ctx.input.bind("spin", &[KeyCode::Space]);
        ctx.input.bind("left", &[KeyCode::ArrowLeft, KeyCode::KeyA]);
        ctx.input
            .bind("right", &[KeyCode::ArrowRight, KeyCode::KeyD]);

        let mut scene = Scene::new();
        scene.background = Color::hex(0x9ecbe8);
        scene.ambient_intensity = 0.3;
        scene.fog = Some(Fog {
            color: scene.background,
            start: 8.0,
            end: 30.0,
        });

        // A crate on a grass plane
        let crate_texture =
            Texture::decode(include_bytes!("../assets/crate.jpg")).expect("Decode crate texture");
        let crate_node = scene.add(
            None,
            Node::mesh(
                Geometry::cube(Vec3::ONE),
                Material::lambert().with_texture(crate_texture),
            )
            .with_name("Crate")
            .with_position(vec3(0.0, 0.5, 0.0)),
        );
        scene.add(
            None,
            Node::mesh(
                Geometry::grid(60.0, 60.0, 30, 30),
                Material::lambert().with_color(Color::hex(0x6aa84f)),
            )
            .with_name("Ground"),
        );

        // A ring of pillars in one instanced draw, with glass orbs on top
        let pillars = (0..PILLARS)
            .map(|i| {
                let angle = (i as f32 + 0.5) / PILLARS as f32 * TAU;
                Mat4::from_translation(vec3(angle.sin() * 5.0, 1.0, angle.cos() * 5.0))
            })
            .collect::<Vec<_>>();
        let orbs = pillars
            .iter()
            .map(|m| Mat4::from_translation(m.translation() + vec3(0.0, 1.35, 0.0)))
            .collect();
        scene.add(
            None,
            Node::instanced(
                Geometry::cylinder(0.3, 2.0, 16),
                Material::lambert().with_color(Color::hex(0xd9d2c5)),
                pillars,
            )
            .with_tag("pillars"),
        );
        scene.add(
            None,
            Node::instanced(
                Geometry::sphere(0.35, 16, 10),
                Material::lambert()
                    .with_color(Color::rgba(120, 180, 255, 140))
                    .with_alpha(AlphaMode::Blend),
                orbs,
            ),
        );

        // A sun, an orbiting warm point light with a glowing bulb and a camera
        scene.add(
            None,
            Node::light(SceneLight::directional(Color::hex(0xfff4e0), 0.8))
                .with_position(vec3(3.0, 6.0, 4.0))
                .looking_at(Vec3::ZERO),
        );
        let light = scene.add(
            None,
            Node::light(SceneLight::point(Color::hex(0xff9933), 2.5, 6.0)).with_name("Lamp"),
        );
        scene.add(
            Some(light),
            Node::mesh(
                Geometry::sphere(0.12, 12, 8),
                Material::unlit()
                    .with_color(Color::hex(0xffcc66))
                    .without_fog(),
            ),
        );
        let camera = scene.add(
            None,
            Node::camera(Camera::perspective(60.0, 0.1, 100.0))
                .with_position(vec3(0.0, 3.5, 8.0))
                .looking_at(vec3(0.0, 0.5, 0.0)),
        );

        Self {
            scene,
            crate_node,
            light,
            camera,
            spin: true,
            speed: 1.0,
            fog: true,
            jump: 0.0,
            angle: 0.0,
            jump_sound: Sound::from_sfxr(&sfxr::Sample::jump(Some(3))),
            click_sound: Sound::from_sfxr(&sfxr::Sample::blip(Some(5))),
        }
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        if ctx.input.pressed("spin") {
            self.spin = !self.spin;
        }

        // Orbit the camera with the arrow keys, spin the crate and move the lamp
        self.angle += ctx.input.axis("left", "right") * dt * 1.5;
        let camera = self.scene.node_mut(self.camera);
        camera.position = vec3(self.angle.sin() * 8.0, 3.5, self.angle.cos() * 8.0);
        camera.look_at(vec3(0.0, 0.5, 0.0));
        let t = ctx.time.elapsed as f32;
        self.scene.node_mut(self.light).position =
            vec3((t * 0.7).sin() * 3.0, 1.5, (t * 0.7).cos() * 3.0);
        let crate_node = self.scene.node_mut(self.crate_node);
        if self.spin {
            crate_node.rotation *= Quat::from_rotation_y(dt * self.speed);
        }

        // Click the crate to make it jump
        self.jump = (self.jump - dt * 2.5).max(0.0);
        crate_node.position.y = 0.5 + (self.jump * std::f32::consts::PI).sin() * 1.2;
        if ctx.input.button_pressed(MouseButton::Left)
            && !ctx.pointer_over_ui()
            && self.jump == 0.0
            && let Some(pointer) = ctx.input.pointer()
            && let Some(ray) = self.scene.camera_ray(self.camera, pointer, ctx.size())
        {
            let bounds = Geometry::cube(Vec3::ONE)
                .bounds()
                .transform(&self.scene.node(self.crate_node).world_transform());
            if ray.intersect_aabb(&bounds).is_some() {
                self.jump = 1.0;
                ctx.audio.play(&self.jump_sound);
            }
        }
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame<'_>) {
        frame.scene(&mut self.scene, self.camera);
        let fps = ctx.time.fps;
        let mut clicked = false;
        frame.ui(|ui| {
            ui.panel(Anchor::TopLeft, |ui| {
                ui.label("plaatengine cube");
                ui.label(format!("{fps} fps"));
                clicked |= ui.checkbox("Spin (space)", &mut self.spin);
                clicked |= ui.checkbox("Fog", &mut self.fog);
                ui.slider("Speed", &mut self.speed, 0.0..=5.0);
                ui.row(|ui| {
                    if ui.button("Reset") {
                        self.speed = 1.0;
                        self.angle = 0.0;
                        clicked = true;
                    }
                    let muted = ctx.audio.muted();
                    if ui.button(if muted { "Unmute" } else { "Mute" }) {
                        ctx.audio.set_muted(!muted);
                        clicked = true;
                    }
                });
            });
            ui.panel(Anchor::BottomCenter, |ui| {
                ui.label("Click the crate, arrow keys orbit, F3 shows stats");
            });
        });
        if clicked {
            ctx.audio.play(&self.click_sound);
        }
        self.scene.fog = self.fog.then_some(Fog {
            color: self.scene.background,
            start: 8.0,
            end: 30.0,
        });

        // A crosshair under the pointer
        if let Some(Vec2 { x, y }) = ctx.input.pointer()
            && !ctx.input.is_touch()
        {
            let draw = frame.draw();
            draw.line(
                Vec2 { x: x - 6.0, y },
                Vec2 { x: x + 6.0, y },
                1.5,
                Color::WHITE,
            );
            draw.line(
                Vec2 { x, y: y - 6.0 },
                Vec2 { x, y: y + 6.0 },
                1.5,
                Color::WHITE,
            );
        }
    }
}

plaatengine::game!(
    Demo,
    Config::new("plaatengine Cube")
        .app_id("nl.bplaat.plaatengine.cube")
        .background(Color::hex(0x9ecbe8))
);

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_scene_under_the_hud() {
        let snapshot = plaatengine::testing::render::<Demo>(&config(), 30, 480, 360);
        if let Some(path) = std::env::var_os("PLAATENGINE_SNAPSHOT") {
            std::fs::write(path, snapshot.to_png()).expect("Write snapshot");
        }
        // The sky at the top right, the ground at the bottom and the crate in the middle
        let sky = snapshot.pixel(470, 10);
        assert!(sky.b > sky.r && sky.b > 180, "sky {sky:?}");
        let ground = snapshot.pixel(20, 300);
        assert!(
            ground.g > ground.r && ground.g > ground.b,
            "ground {ground:?}"
        );
        let middle = snapshot.pixel(240, 200);
        assert_ne!(middle, sky);
    }
}

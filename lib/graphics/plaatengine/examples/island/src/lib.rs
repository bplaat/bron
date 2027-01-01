/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Walk over an island loaded from a `.scene.json` with a heightmap terrain, glTF trees and rocks
//! placed as prefabs, and a cabin. Look at a tree to read the wood from its glTF extras. The sea
//! has a custom water shader on webgpu over its plain blended material.

use plaatengine::math::{Color, Quat, Ray, Vec3, vec2, vec3};
use plaatengine::{
    Anchor, Camera, Config, Context, CustomShader, Frame, Game, KeyCode, MouseButton, Node, NodeId,
    NodeKind, Scene,
};

/// The cooked assets, see `build.rs`.
#[derive(cargo_bundle_assets::Assets)]
#[folder = "$OUT_DIR/assets"]
struct Assets;

const EYE_HEIGHT: f32 = 1.7;
const WALK_SPEED: f32 = 6.0;
const PLAYER_RADIUS: f32 = 0.4;
const LOOK_SPEED: f32 = 0.0025;
const REACH: f32 = 8.0;

/// The island game.
pub struct Island {
    scene: Scene,
    camera: NodeId,
    position: Vec3,
    yaw: f32,
    pitch: f32,
    looking_at: Option<String>,
    water: Option<NodeId>,
}

impl Island {
    fn eye(&self) -> Vec3 {
        self.position + vec3(0.0, EYE_HEIGHT, 0.0)
    }

    /// Pushes the player out of the trees, rocks and the cabin.
    fn collide(&mut self) {
        let obstacles = self
            .scene
            .iter()
            .filter(|(_, node)| node.collision.is_some())
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        for id in obstacles {
            let Some(bounds) = self.scene.collision_bounds(id) else {
                continue;
            };
            let (min, max) = (
                bounds.min - Vec3::splat(PLAYER_RADIUS),
                bounds.max + Vec3::splat(PLAYER_RADIUS),
            );
            let p = self.position;
            if p.x > min.x
                && p.x < max.x
                && p.z > min.z
                && p.z < max.z
                && self.eye().y > bounds.min.y
            {
                // Leave by the nearest side
                let exits = [
                    (p.x - min.x, vec3(min.x, p.y, p.z)),
                    (max.x - p.x, vec3(max.x, p.y, p.z)),
                    (p.z - min.z, vec3(p.x, p.y, min.z)),
                    (max.z - p.z, vec3(p.x, p.y, max.z)),
                ];
                if let Some((_, exit)) = exits.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
                    self.position = exit;
                }
            }
        }
    }

    /// The name and wood of the nearest obstacle in the middle of the view.
    fn describe_target(&self) -> Option<String> {
        let forward = Quat::from_euler(self.pitch, self.yaw, 0.0) * -Vec3::Z;
        let ray = Ray {
            origin: self.eye(),
            direction: forward,
        };
        let (id, distance) = self.scene.raycast(&ray)?;
        if distance > REACH {
            return None;
        }
        let node = self.scene.node(id);
        // The wood is in the extras of the glTF node inside the prefab
        let wood = self
            .scene
            .iter()
            .filter(|(child, _)| self.is_inside(*child, id))
            .find_map(|(_, child)| child.prop("wood").and_then(plaatengine::Prop::as_f32));
        Some(match wood {
            Some(wood) => format!("{}: {wood} wood", node.name),
            None => node.name.clone(),
        })
    }

    fn is_inside(&self, mut id: NodeId, ancestor: NodeId) -> bool {
        while let Some(parent) = self.scene.node(id).parent() {
            if parent == ancestor {
                return true;
            }
            id = parent;
        }
        false
    }
}

impl Game for Island {
    fn init(ctx: &mut Context) -> Self {
        ctx.input
            .bind("forward", &[KeyCode::KeyW, KeyCode::ArrowUp]);
        ctx.input.bind("back", &[KeyCode::KeyS, KeyCode::ArrowDown]);
        ctx.input.bind("left", &[KeyCode::KeyA, KeyCode::ArrowLeft]);
        ctx.input
            .bind("right", &[KeyCode::KeyD, KeyCode::ArrowRight]);

        let mut scene = Scene::load(&mut ctx.assets, "scenes/island.scene.json")
            .expect("Load the island scene");
        let spawn = scene.find_tagged("spawn").next().expect("Spawn marker");
        let position = scene.node(spawn).world_position();
        let camera = scene.add(None, Node::camera(Camera::perspective(70.0, 0.1, 300.0)));
        let water = scene.find_tagged("water").next();
        if let Some(water) = water
            && let NodeKind::Mesh { material, .. } = &mut scene.node_mut(water).kind
        {
            material.shader = Some(
                CustomShader::new(plaatengine::shader!("water.wgsl", "vs_water", "fs_water"))
                    .with_uniforms(&[0.0; 4]),
            );
        }
        Self {
            scene,
            camera,
            position,
            yaw: 0.0,
            pitch: -0.15,
            looking_at: None,
            water,
        }
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        // Click to look around with the mouse, Escape gives the pointer back
        if ctx.input.button_pressed(MouseButton::Left) && !ctx.pointer_over_ui() {
            ctx.set_pointer_lock(true);
        }
        if ctx.input.key_pressed(KeyCode::Escape) {
            ctx.set_pointer_lock(false);
        }
        if ctx.pointer_locked() || ctx.input.button_down(MouseButton::Right) {
            let delta = ctx.input.mouse_delta();
            self.yaw -= delta.x * LOOK_SPEED;
            self.pitch = (self.pitch - delta.y * LOOK_SPEED).clamp(-1.5, 1.5);
        }

        // Walk where the camera looks, on the terrain and not into the sea
        let turn = Quat::from_rotation_y(self.yaw);
        let walk = vec2(
            ctx.input.axis("left", "right"),
            ctx.input.axis("back", "forward"),
        );
        if walk.length() > 0.0 {
            let step = turn * vec3(walk.x, 0.0, -walk.y).normalize() * (WALK_SPEED * dt);
            let next = self.position + step;
            let terrain = self.scene.terrain.as_ref().expect("Island terrain");
            let size = terrain.size() * 0.5;
            if terrain.height_at(next.x, next.z) > 0.6
                && next.x.abs() < size.x
                && next.z.abs() < size.y
            {
                self.position = next;
            }
            self.collide();
        }
        if let Some(terrain) = &self.scene.terrain {
            self.position.y = terrain.height_at(self.position.x, self.position.z);
        }
        let (eye, rotation) = (self.eye(), Quat::from_euler(self.pitch, self.yaw, 0.0));
        let camera = self.scene.node_mut(self.camera);
        camera.position = eye;
        camera.rotation = rotation;
        self.looking_at = self.describe_target();

        // The waves move with the time
        if let Some(water) = self.water
            && let NodeKind::Mesh { material, .. } = &mut self.scene.node_mut(water).kind
            && let Some(shader) = &mut material.shader
        {
            shader.set_uniforms(&[ctx.time.elapsed as f32, 0.0, 0.0, 0.0]);
        }
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame<'_>) {
        frame.scene(&mut self.scene, self.camera);
        let looking_at = self.looking_at.clone();
        let locked = ctx.pointer_locked();
        frame.ui(|ui| {
            ui.panel(Anchor::TopLeft, |ui| {
                ui.label("plaatengine island");
                ui.label(format!("{} fps", ctx.time.fps));
            });
            ui.panel(Anchor::BottomCenter, |ui| {
                ui.label(if locked {
                    "WASD to walk, Escape frees the mouse"
                } else {
                    "Click to look around, WASD to walk"
                });
            });
        });
        let center = ctx.size() * 0.5;
        let draw = frame.draw();
        if let Some(target) = &looking_at {
            let width = draw.text_width(target, 16.0);
            draw.text(
                target,
                center.x - width * 0.5,
                center.y + 14.0,
                16.0,
                Color::WHITE,
            );
        }
        draw.line(
            center - vec2(6.0, 0.0),
            center + vec2(6.0, 0.0),
            1.5,
            Color::WHITE,
        );
        draw.line(
            center - vec2(0.0, 6.0),
            center + vec2(0.0, 6.0),
            1.5,
            Color::WHITE,
        );
    }
}

plaatengine::game!(
    Island,
    Config::new("plaatengine Island")
        .app_id("nl.bplaat.plaatengine.island")
        .background(Color::hex(0x9fd3f0))
        .assets::<Assets>()
);

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_loads_and_renders_terrain_trees_and_sky() {
        let snapshot = plaatengine::testing::render::<Island>(&config(), 10, 480, 320);
        if let Some(path) = std::env::var_os("PLAATENGINE_SNAPSHOT") {
            std::fs::write(path, snapshot.to_png()).expect("Write snapshot");
        }
        let sky = snapshot.pixel(250, 3);
        assert!(sky.b > 200 && sky.b > sky.r, "sky {sky:?}");
        let ground = snapshot.pixel(240, 310);
        assert_ne!(ground, sky);
    }

    #[test]
    fn the_player_stands_on_the_terrain() {
        let mut ctx = plaatengine::testing::context(&config(), 480.0, 320.0);
        let mut island = Island::init(&mut ctx);
        island.update(&mut ctx, 1.0 / 60.0);
        let terrain = island.scene.terrain.as_ref().expect("Terrain");
        let ground = terrain.height_at(island.position.x, island.position.z);
        assert!((island.position.y - ground).abs() < 1e-4);
        assert!(island.scene.find_tagged("tree").count() == 60);
    }
}

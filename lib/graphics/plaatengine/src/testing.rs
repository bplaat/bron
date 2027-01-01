/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Runs games without a window, for snapshot tests and screenshots: frames are rendered into a
//! bitmap and the time moves a fixed 1/60 second per frame, so every run draws the same.

use crate::audio::Audio;
use crate::math::{Color, vec2};
use crate::platform::Window;
use crate::render::ActiveBackend;
use crate::renderer::Renderer;
use crate::storage::Storage;
use crate::{Config, Context, Game, Host};

/// The RGBA8 pixels of a rendered frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// The tightly packed sRGB pixels with straight alpha, the red byte first.
    pub pixels: Vec<u8>,
}

impl Snapshot {
    /// The color of a pixel.
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        let i = ((y * self.width + x) * 4) as usize;
        Color::rgba(
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        )
    }

    /// The frame as a PNG file.
    pub fn to_png(&self) -> Vec<u8> {
        image::Bitmap::new(self.width, self.height, self.pixels.clone())
            .and_then(|bitmap| image::encode(&bitmap, image::Format::Png))
            .expect("Encode snapshot")
    }
}

/// A context with the assets of a config but without a window, audio or saved settings, for
/// testing the updates of a game.
pub fn context(config: &Config, width: f32, height: f32) -> Context {
    Context::new(
        config,
        Window::headless(),
        vec2(width, height),
        [0.0; 4],
        Audio::silent(),
        Storage::memory(),
    )
}

/// Runs a game headless with a config for a number of frames at 60 frames per second and
/// returns the last frame, rendered at a size in pixels.
pub fn render<G: Game>(config: &Config, frames: u32, width: u32, height: u32) -> Snapshot {
    let mut ctx = context(config, width as f32, height as f32);
    let game = G::init(&mut ctx);
    let mut host = Host::new(
        game,
        ctx,
        Renderer::new(ActiveBackend::headless(width, height)),
        60.0,
    );
    for frame in 1..=frames.max(1) {
        host.frame(f64::from(frame) / 60.0);
    }
    let bitmap = host
        .renderer
        .backend
        .read_bitmap()
        .expect("Read headless frame");
    Snapshot {
        width: bitmap.width(),
        height: bitmap.height(),
        pixels: bitmap.into_data(),
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Aabb, Vec3, vec3};
    use crate::{
        Camera, CustomShader, Frame, Geometry, Material, Node, NodeId, Scene, StorageBuffer,
        VertexFormat, VertexLayout,
    };

    struct Plane {
        scene: Scene,
        camera: NodeId,
    }

    impl Game for Plane {
        fn init(_ctx: &mut Context) -> Self {
            let mut scene = Scene::new();
            scene.background = Color::BLACK;
            scene.ambient_intensity = 1.0;
            scene.add(
                None,
                Node::mesh(
                    Geometry::plane(4.0, 4.0),
                    Material::lambert().with_color(Color::rgb(0, 255, 0)),
                ),
            );
            scene.add(
                None,
                Node::mesh(
                    Geometry::cube(Vec3::splat(0.5)),
                    Material::unlit().with_color(Color::rgb(255, 0, 0)),
                )
                .with_position(vec3(1.0, 0.25, 1.0)),
            );
            let camera = scene.add(
                None,
                Node::camera(Camera::perspective(60.0, 0.1, 100.0))
                    .with_position(vec3(0.0, 4.0, 3.0))
                    .looking_at(Vec3::ZERO),
            );
            Self { scene, camera }
        }

        fn update(&mut self, _ctx: &mut Context, _dt: f32) {}

        fn render(&mut self, _ctx: &mut Context, frame: &mut Frame<'_>) {
            frame.scene(&mut self.scene, self.camera);
        }
    }

    /// A cube drawn by a custom shader in its uniform color, and two quads of custom vertex data
    /// that sample the layers of a texture array at offsets from the storage.
    struct Custom {
        scene: Scene,
        camera: NodeId,
    }

    impl Game for Custom {
        fn init(_ctx: &mut Context) -> Self {
            let mut scene = Scene::new();
            scene.background = Color::BLACK;
            let solid = |r, g, b| crate::Texture::from_rgba(1, 1, vec![r, g, b, 255]);
            let shader =
                CustomShader::new(crate::shader!("custom_test.wgsl", "vs_mesh", "fs_mesh"))
                    .with_uniforms(&[1.0, 0.0, 1.0, 1.0])
                    .with_layers(crate::TextureArray::new(vec![
                        solid(255, 0, 0),
                        solid(0, 0, 255),
                    ]))
                    .with_storage(StorageBuffer::new(
                        [[-1.5_f32, 0.0, 1.0, 0.0], [0.5, 0.0, 1.0, 0.0]]
                            .as_flattened()
                            .iter()
                            .flat_map(|f| f.to_ne_bytes())
                            .collect(),
                    ));
            scene.add(
                None,
                Node::mesh(
                    Geometry::cube(Vec3::splat(1.0)),
                    Material::unlit()
                        .with_color(Color::rgb(0, 255, 0))
                        .with_shader(shader.clone()),
                )
                .with_position(vec3(0.0, 0.0, -1.0)),
            );
            // Layer 0 at the first offset, layer 1 at the second
            let quads: Vec<u8> = [[0_u32, 0], [1, 1]]
                .as_flattened()
                .iter()
                .flat_map(|i| i.to_ne_bytes())
                .collect();
            let quad_shader = CustomShader {
                shader: crate::shader!("custom_test.wgsl", "vs_quad", "fs_quad"),
                ..shader
            };
            scene.add(
                None,
                Node::mesh(
                    Geometry::custom(
                        quads,
                        VertexLayout::per_instance(&[VertexFormat::Uint32x2], 6),
                        Aabb {
                            min: vec3(-2.0, -1.0, -1.0),
                            max: vec3(2.0, 1.0, 2.0),
                        },
                    ),
                    Material::unlit().double_sided().with_shader(quad_shader),
                ),
            );
            let camera = scene.add(
                None,
                Node::camera(Camera::perspective(60.0, 0.1, 100.0))
                    .with_position(vec3(0.0, 5.0, 0.01))
                    .looking_at(Vec3::ZERO),
            );
            Self { scene, camera }
        }

        fn update(&mut self, _ctx: &mut Context, _dt: f32) {}

        fn render(&mut self, _ctx: &mut Context, frame: &mut Frame<'_>) {
            frame.scene(&mut self.scene, self.camera);
        }
    }

    #[test]
    fn custom_shaders_read_uniforms_layers_storage_and_vertex_data() {
        let snapshot = render::<Custom>(&Config::new("Custom"), 1, 64, 64);
        if let Some(path) = std::env::var_os("PLAATENGINE_SNAPSHOT") {
            std::fs::write(path, snapshot.to_png()).expect("Write snapshot");
        }
        // The cube in the top half, the quads below it on the left and the right
        assert_eq!(snapshot.pixel(32, 20), Color::rgb(255, 0, 255));
        assert_eq!(snapshot.pixel(20, 36), Color::rgb(255, 0, 0));
        assert_eq!(snapshot.pixel(43, 36), Color::rgb(0, 0, 255));
    }

    #[test]
    fn front_faces_turn_towards_the_camera() {
        let snapshot = render::<Plane>(&Config::new("Plane"), 1, 64, 64);
        if let Some(path) = std::env::var_os("PLAATENGINE_SNAPSHOT") {
            std::fs::write(path, snapshot.to_png()).expect("Write snapshot");
        }
        assert_eq!(snapshot.pixel(32, 20), Color::rgb(0, 255, 0));
    }
}

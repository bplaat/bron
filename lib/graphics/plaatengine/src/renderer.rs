/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Turns a scene into fixed function draws: it updates the transforms, culls against the camera,
//! picks the lights, sorts the opaque draws by material and the transparent ones from back to
//! front, and uploads geometries and textures the first time they are drawn.

use std::collections::HashMap;
use std::rc::{Rc, Weak};

use crate::geometry::{Geometry, GeometryData};
use crate::material::{Material, Texture, TextureAsset};
use crate::math::{Frustum, Mat4, Vec3};
use crate::render::{
    ActiveBackend, Backend, Environment, Light, MAX_LIGHTS, MaterialState, Rect, Vertex,
};
use crate::scene::{NodeId, NodeKind, Scene, SceneLight};

type Mesh = <ActiveBackend as Backend>::Mesh;
type GpuTexture = <ActiveBackend as Backend>::Texture;

/// How many draws the last frame had, for the debug overlay.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    /// The draw calls.
    pub draws: usize,
    /// The drawn instances.
    pub instances: usize,
}

struct DrawItem<'a> {
    geometry: &'a Geometry,
    material: &'a Material,
    transforms: Vec<Mat4>,
    distance: f32,
}

pub(crate) struct Renderer {
    pub(crate) backend: ActiveBackend,
    meshes: HashMap<usize, (Weak<GeometryData>, Mesh)>,
    textures: HashMap<usize, (Weak<TextureAsset>, GpuTexture)>,
    pub(crate) stats: RenderStats,
}

impl Renderer {
    pub(crate) fn new(backend: ActiveBackend) -> Self {
        Self {
            backend,
            meshes: HashMap::new(),
            textures: HashMap::new(),
            stats: RenderStats::default(),
        }
    }

    /// Starts a frame, false when nothing can be drawn now.
    pub(crate) fn begin(&mut self) -> bool {
        self.stats = RenderStats::default();
        self.meshes
            .retain(|_, (geometry, _)| geometry.strong_count() > 0);
        self.textures
            .retain(|_, (texture, _)| texture.strong_count() > 0);
        self.backend.begin()
    }

    fn mesh(&mut self, geometry: &Geometry) -> &Mesh {
        let backend = &mut self.backend;
        &self
            .meshes
            .entry(geometry.0.id)
            .or_insert_with(|| {
                (
                    Rc::downgrade(&geometry.0),
                    backend.create_mesh(&geometry.0.vertices, &geometry.0.indices),
                )
            })
            .1
    }

    pub(crate) fn texture(&mut self, texture: &Texture) -> &GpuTexture {
        let backend = &mut self.backend;
        &self
            .textures
            .entry(texture.0.id)
            .or_insert_with(|| {
                (
                    Rc::downgrade(&texture.0),
                    backend.create_texture(&texture.0.data),
                )
            })
            .1
    }

    /// Sets the material state and texture of the following draws.
    pub(crate) fn material(&mut self, state: &MaterialState, texture: Option<&Texture>) {
        match texture {
            Some(texture) => {
                self.texture(texture);
                let gpu = &self.textures[&texture.0.id].1;
                self.backend.material(state, Some(gpu));
            }
            None => self.backend.material(state, None),
        }
    }

    /// The size of the drawing surface in pixels.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.backend.size()
    }

    /// The part of the surface the following draws go to.
    pub(crate) fn backend_viewport(&mut self, rect: Rect) {
        self.backend.viewport(rect);
    }

    /// The view and projection matrices of the following draws.
    pub(crate) fn backend_camera(&mut self, view: &Mat4, projection: &Mat4) {
        self.backend.camera(view, projection);
    }

    /// Draws immediate triangles with the current state.
    pub(crate) fn draw_immediate(&mut self, vertices: &[Vertex]) {
        if !vertices.is_empty() {
            self.stats.draws += 1;
            self.backend.draw_immediate(vertices);
        }
    }

    /// Draws a scene from a camera into a viewport in pixels.
    pub(crate) fn render(&mut self, scene: &mut Scene, camera: NodeId, viewport: Rect) {
        scene.update();
        let Some(camera_node) = scene.get(camera) else {
            return;
        };
        let NodeKind::Camera(camera) = &camera_node.kind else {
            return;
        };
        let camera_position = camera_node.world_position();
        let view = camera_node.world_transform().inverse();
        let projection = camera.projection_matrix(viewport.width / viewport.height.max(1.0));
        let view_projection = projection * view;
        let frustum = Frustum::from_view_projection(&view_projection);

        // Collect the lights and the visible draws
        let mut lights = Vec::new();
        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        for (_, node) in scene.iter() {
            if !node.is_world_visible() {
                continue;
            }
            let world = node.world_transform();
            let (geometry, material, transforms) = match &node.kind {
                NodeKind::Light(light) => {
                    lights.push(scene_light(light, &world, camera_position));
                    continue;
                }
                NodeKind::Mesh { geometry, material } => (geometry, material, vec![world]),
                NodeKind::Instanced {
                    geometry,
                    material,
                    instances,
                } => (
                    geometry,
                    material,
                    instances.iter().map(|instance| world * *instance).collect(),
                ),
                NodeKind::Group | NodeKind::Camera(_) | NodeKind::Marker(_) => continue,
            };
            let bounds = geometry.bounds();
            let transforms: Vec<Mat4> = transforms
                .into_iter()
                .filter(|m| frustum.intersects_aabb(&bounds.transform(m)))
                .collect();
            if transforms.is_empty() {
                continue;
            }
            let distance = (world.transform_point(bounds.center()) - camera_position).length();
            let item = DrawItem {
                geometry,
                material,
                transforms,
                distance,
            };
            if material.is_transparent() {
                transparent.push(item);
            } else {
                opaque.push(item);
            }
        }
        // Directional lights first, then the nearest point lights
        lights.sort_by(|a: &(f32, Light), b| a.0.total_cmp(&b.0));
        let lights = lights
            .into_iter()
            .take(MAX_LIGHTS)
            .map(|(_, light)| light)
            .collect();
        opaque.sort_by_key(|item| {
            (
                item.material
                    .texture
                    .as_ref()
                    .map_or(0, |texture| texture.0.id),
                item.geometry.0.id,
            )
        });
        transparent.sort_by(|a, b| b.distance.total_cmp(&a.distance));

        // Draw them
        self.backend.clear(scene.background);
        self.backend.viewport(viewport);
        self.backend.camera(&view, &projection);
        self.backend.environment(&Environment {
            ambient: scene.ambient,
            ambient_intensity: scene.ambient_intensity,
            lights,
            fog: scene.fog,
            camera_position,
        });
        for item in opaque.iter().chain(&transparent) {
            self.material(&item.material.state(), item.material.texture.as_ref());
            #[cfg(webgpu)]
            if let Some(custom) = &item.material.shader {
                self.draw_custom(item, custom);
                continue;
            }
            let count = item.geometry.0.indices.len() as u32;
            self.mesh(item.geometry);
            let mesh = &self.meshes[&item.geometry.0.id].1;
            self.backend.draw(mesh, 0..count, &item.transforms);
            self.stats.draws += 1;
            self.stats.instances += item.transforms.len();
        }
    }
}

impl Renderer {
    /// Draws an item with its custom shader, a custom geometry with its own vertex data.
    #[cfg(webgpu)]
    fn draw_custom(&mut self, item: &DrawItem<'_>, custom: &crate::shader::CustomShader) {
        use crate::render::CustomSource;
        if item.geometry.0.custom.is_some() {
            self.backend.draw_custom(
                custom,
                &CustomSource::Vertices(&item.geometry.0),
                &item.transforms,
            );
        } else {
            let count = item.geometry.0.indices.len() as u32;
            self.mesh(item.geometry);
            let mesh = &self.meshes[&item.geometry.0.id].1;
            self.backend.draw_custom(
                custom,
                &CustomSource::Mesh(mesh, 0..count),
                &item.transforms,
            );
        }
        self.stats.draws += item.transforms.len();
        self.stats.instances += item.transforms.len();
    }
}

/// The light of a node, with its sort key: directional lights first, then by distance.
fn scene_light(light: &SceneLight, world: &Mat4, camera: Vec3) -> (f32, Light) {
    match *light {
        SceneLight::Directional { color, intensity } => (
            -1.0,
            Light::Directional {
                direction: world.transform_vector(-Vec3::Z).normalize(),
                color,
                intensity,
            },
        ),
        SceneLight::Point {
            color,
            intensity,
            range,
        } => {
            let position = world.translation();
            (
                (position - camera).length(),
                Light::Point {
                    position,
                    color,
                    intensity,
                    range,
                },
            )
        }
    }
}

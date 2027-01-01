/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The cooked assets of a game: textures, sounds, glTF models and scenes, loaded once by path
//! and shared after that.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use serde::de::DeserializeOwned;

use crate::audio::Sound;
use crate::format::{
    Collision, CookedCollision, CookedKind, CookedMaterial, CookedModelNode, CookedNode,
    CookedScene, Shape,
};
use crate::geometry::Geometry;
use crate::material::{Material, Texture};
use crate::math::{Aabb, Vec3, vec2};
use crate::scene::{Node, NodeId, NodeKind, Scene};
use crate::terrain::Terrain;

/// How deep scenes may be placed in each other, against scenes that contain themselves.
const MAX_NESTING: u32 = 16;

/// Why an asset could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetError {
    /// There is no asset with the path.
    Missing(String),
    /// The asset could not be read, with the reason.
    Invalid(String, String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(f, "Missing asset {path}"),
            Self::Invalid(path, reason) => write!(f, "Invalid asset {path}: {reason}"),
        }
    }
}

impl std::error::Error for AssetError {}

/// Reads the bytes of an asset by its path.
pub type AssetSource = Rc<dyn Fn(&str) -> Option<Cow<'static, [u8]>>>;

/// A glTF model loaded from the assets, add it to a scene with [`Scene::add_model`].
#[derive(Debug)]
pub struct Model {
    materials: Vec<Material>,
    meshes: Vec<Vec<(Geometry, usize)>>,
    nodes: Vec<CookedModelNode>,
    roots: Vec<u32>,
}

/// The cooked assets of a game, see `plaatengine::build`.
#[derive(Default)]
pub struct Assets {
    source: Option<AssetSource>,
    textures: HashMap<(String, bool), Texture>,
    sounds: HashMap<String, Sound>,
    models: HashMap<String, Rc<Model>>,
    scenes: HashMap<String, Rc<CookedScene>>,
    shapes: HashMap<String, Geometry>,
}

impl fmt::Debug for Assets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Assets")
            .field("textures", &self.textures.len())
            .field("models", &self.models.len())
            .field("scenes", &self.scenes.len())
            .finish_non_exhaustive()
    }
}

impl Assets {
    /// Assets read by a function.
    pub fn from_source(source: AssetSource) -> Self {
        Self {
            source: Some(source),
            ..Self::default()
        }
    }

    /// Assets read from a folder, like the cooked assets in `OUT_DIR`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_dir(dir: impl Into<std::path::PathBuf>) -> Self {
        let dir = dir.into();
        Self::from_source(Rc::new(move |path| {
            std::fs::read(dir.join(path)).ok().map(Cow::Owned)
        }))
    }

    /// The bytes of an asset.
    pub fn bytes(&self, path: &str) -> Result<Cow<'static, [u8]>, AssetError> {
        self.source
            .as_ref()
            .and_then(|source| source(path))
            .ok_or_else(|| AssetError::Missing(path.to_string()))
    }

    fn decode<T: DeserializeOwned>(&self, path: &str) -> Result<T, AssetError> {
        postcard::from_bytes(&self.bytes(path)?)
            .map_err(|error| AssetError::Invalid(path.to_string(), error.to_string()))
    }

    /// A PNG or JPG texture.
    pub fn texture(&mut self, path: &str) -> Result<Texture, AssetError> {
        self.texture_with(path, false)
    }

    fn texture_with(&mut self, path: &str, pixelated: bool) -> Result<Texture, AssetError> {
        let key = (path.to_string(), pixelated);
        if let Some(texture) = self.textures.get(&key) {
            return Ok(texture.clone());
        }
        let texture = Texture::decode(&self.bytes(path)?)
            .map_err(|error| AssetError::Invalid(path.to_string(), error.to_string()))?;
        let texture = if pixelated {
            texture.pixelated()
        } else {
            texture
        };
        self.textures.insert(key, texture.clone());
        Ok(texture)
    }

    /// A WAV sound.
    pub fn sound(&mut self, path: &str) -> Result<Sound, AssetError> {
        if let Some(sound) = self.sounds.get(path) {
            return Ok(sound.clone());
        }
        let sound = Sound::from_wav(&self.bytes(path)?)
            .map_err(|error| AssetError::Invalid(path.to_string(), error.to_string()))?;
        self.sounds.insert(path.to_string(), sound.clone());
        Ok(sound)
    }

    /// A glTF model, `.glb` or `.gltf`.
    pub fn model(&mut self, path: &str) -> Result<Rc<Model>, AssetError> {
        if let Some(model) = self.models.get(path) {
            return Ok(model.clone());
        }
        let cooked: crate::format::CookedModel = self.decode(path)?;
        let materials = cooked
            .materials
            .iter()
            .map(|material| self.material(material))
            .collect::<Result<Vec<_>, _>>()?;
        let meshes = cooked
            .meshes
            .into_iter()
            .map(|primitives| {
                primitives
                    .into_iter()
                    .map(|p| (Geometry::new(p.vertices, p.indices), p.material as usize))
                    .collect()
            })
            .collect();
        let model = Rc::new(Model {
            materials,
            meshes,
            nodes: cooked.nodes,
            roots: cooked.roots,
        });
        self.models.insert(path.to_string(), model.clone());
        Ok(model)
    }

    fn scene_data(&mut self, path: &str) -> Result<Rc<CookedScene>, AssetError> {
        if let Some(scene) = self.scenes.get(path) {
            return Ok(scene.clone());
        }
        let scene = Rc::new(self.decode::<CookedScene>(path)?);
        self.scenes.insert(path.to_string(), scene.clone());
        Ok(scene)
    }

    fn material(&mut self, cooked: &CookedMaterial) -> Result<Material, AssetError> {
        let mut material = if cooked.lit {
            Material::lambert()
        } else {
            Material::unlit()
        };
        material.color = cooked.color;
        material.alpha = cooked.alpha;
        material.double_sided = cooked.double_sided;
        material.fog = cooked.fog;
        material.repeat = cooked.repeat;
        if let Some(path) = &cooked.texture {
            material.texture = Some(self.texture_with(path, cooked.pixelated)?);
        }
        Ok(material)
    }

    fn shape(&mut self, shape: Shape) -> Geometry {
        self.shapes
            .entry(format!("{shape:?}"))
            .or_insert_with(|| match shape {
                Shape::Box { size } => Geometry::cube(size),
                Shape::Plane { size } => Geometry::plane(size.x, size.y),
                Shape::Sphere { radius } => Geometry::sphere(radius, 24, 16),
                Shape::Cylinder { radius, height } => Geometry::cylinder(radius, height, 24),
            })
            .clone()
    }
}

// MARK: Scene loading
impl Scene {
    /// Loads a cooked `.scene.json` with its environment, terrain and nodes.
    pub fn load(assets: &mut Assets, path: &str) -> Result<Self, AssetError> {
        let data = assets.scene_data(path)?;
        let mut scene = Self::new();
        if let Some(background) = data.background {
            scene.background = background;
        }
        if let Some((color, intensity)) = data.ambient {
            scene.ambient = color;
            scene.ambient_intensity = intensity;
        }
        scene.fog = data.fog;
        if let Some(cooked) = &data.terrain {
            let terrain = Terrain::new(
                cooked.size,
                cooked.height,
                cooked.columns,
                cooked.rows,
                cooked.heights.clone(),
            );
            let mut material = Material::lambert();
            if let Some(texture) = &cooked.texture {
                material.texture = Some(assets.texture(texture)?.clamped());
            }
            scene.add(
                None,
                Node::mesh(terrain.geometry(), material)
                    .with_name("Terrain")
                    .with_tag("terrain"),
            );
            scene.terrain = Some(terrain);
        }
        for node in &data.nodes {
            scene.add_cooked(assets, None, node, 0)?;
        }
        Ok(scene)
    }

    /// Places the nodes of a cooked `.scene.json` under a new group node, like a prefab; its
    /// environment and terrain are left out.
    pub fn spawn(
        &mut self,
        assets: &mut Assets,
        parent: Option<NodeId>,
        path: &str,
    ) -> Result<NodeId, AssetError> {
        let group = self.add(parent, Node::group());
        self.spawn_children(assets, group, path, 0)?;
        Ok(group)
    }

    fn spawn_children(
        &mut self,
        assets: &mut Assets,
        group: NodeId,
        path: &str,
        depth: u32,
    ) -> Result<(), AssetError> {
        if depth > MAX_NESTING {
            return Err(AssetError::Invalid(
                path.to_string(),
                "scenes are placed in each other too deep".to_string(),
            ));
        }
        let data = assets.scene_data(path)?;
        for node in &data.nodes {
            self.add_cooked(assets, Some(group), node, depth + 1)?;
        }
        Ok(())
    }

    /// Loads a glTF model and adds it under a parent.
    pub fn load_model(
        &mut self,
        assets: &mut Assets,
        parent: Option<NodeId>,
        path: &str,
    ) -> Result<NodeId, AssetError> {
        let model = assets.model(path)?;
        Ok(self.add_model(parent, &model))
    }

    /// Adds the nodes of a model under a new group node.
    pub fn add_model(&mut self, parent: Option<NodeId>, model: &Model) -> NodeId {
        let group = self.add(parent, Node::group());
        for root in &model.roots {
            self.add_model_node(group, model, *root);
        }
        group
    }

    fn add_model_node(&mut self, parent: NodeId, model: &Model, index: u32) {
        let Some(cooked) = model.nodes.get(index as usize) else {
            return;
        };
        let primitives = cooked
            .mesh
            .and_then(|mesh| model.meshes.get(mesh as usize))
            .map_or(&[][..], Vec::as_slice);
        let mesh = |(geometry, material): &(Geometry, usize)| {
            Node::mesh(geometry.clone(), model.materials[*material].clone())
        };
        let mut node = match primitives {
            [primitive] => mesh(primitive),
            _ => Node::group(),
        };
        node.name.clone_from(&cooked.name);
        node.props.clone_from(&cooked.props);
        node.position = cooked.translation;
        node.rotation = cooked.rotation;
        node.scale = cooked.scale;
        let id = self.add(Some(parent), node);
        if primitives.len() > 1 {
            for primitive in primitives {
                self.add(Some(id), mesh(primitive));
            }
        }
        for child in &cooked.children {
            self.add_model_node(id, model, *child);
        }
    }

    fn add_cooked(
        &mut self,
        assets: &mut Assets,
        parent: Option<NodeId>,
        cooked: &CookedNode,
        depth: u32,
    ) -> Result<NodeId, AssetError> {
        let mut node = match &cooked.kind {
            CookedKind::Group | CookedKind::Model(_) | CookedKind::Scene(_) => Node::group(),
            CookedKind::Shape(shape, material) => {
                Node::mesh(assets.shape(*shape), assets.material(material)?)
            }
            CookedKind::Camera(camera) => Node::camera(*camera),
            CookedKind::Light(light) => Node::light(*light),
            CookedKind::Marker(marker) => Node::marker(marker.clone()),
        };
        node.name.clone_from(&cooked.name);
        node.tags.clone_from(&cooked.tags);
        node.props.clone_from(&cooked.props);
        node.position = cooked.position;
        node.rotation = cooked.rotation;
        node.scale = cooked.scale;
        node.visible = cooked.visible;
        let id = self.add(parent, node);
        match &cooked.kind {
            CookedKind::Model(path) => {
                self.load_model(assets, Some(id), path)?;
            }
            CookedKind::Scene(path) => self.spawn_children(assets, id, path, depth)?,
            _ => {}
        }
        for child in &cooked.children {
            self.add_cooked(assets, Some(id), child, depth)?;
        }
        if let Some(collision) = cooked.collision {
            let collision = self.fit_collision(id, collision);
            self.node_mut(id).collision = Some(collision);
        }
        Ok(id)
    }

    /// A collision shape with the size it was given, or else around the node's meshes.
    fn fit_collision(&self, id: NodeId, collision: CookedCollision) -> Collision {
        let local = self
            .bounds(id)
            .transform(&self.node(id).world_transform().inverse());
        let local = if local.is_empty() {
            Aabb {
                min: Vec3::splat(-0.5),
                max: Vec3::splat(0.5),
            }
        } else {
            local
        };
        match collision {
            CookedCollision::Box(size) => Collision::Box {
                center: if size.is_some() {
                    Vec3::ZERO
                } else {
                    local.center()
                },
                half_extents: size.unwrap_or_else(|| local.size()) * 0.5,
            },
            CookedCollision::Sphere(radius) => Collision::Sphere {
                center: if radius.is_some() {
                    Vec3::ZERO
                } else {
                    local.center()
                },
                radius: radius.unwrap_or_else(|| {
                    let size = local.size();
                    vec2(size.x, size.z).length().max(size.y) * 0.5
                }),
            },
        }
    }
}

impl Model {
    /// The nodes with a mesh, for games that take models apart.
    pub fn meshes(&self) -> impl Iterator<Item = (&Geometry, &Material)> {
        self.meshes
            .iter()
            .flatten()
            .map(|(geometry, material)| (geometry, &self.materials[*material]))
    }
}

impl NodeKind {
    /// The geometry of a mesh or instanced node.
    pub const fn geometry(&self) -> Option<&Geometry> {
        match self {
            Self::Mesh { geometry, .. } | Self::Instanced { geometry, .. } => Some(geometry),
            _ => None,
        }
    }
}

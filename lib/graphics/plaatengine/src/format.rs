/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The cooked assets: the build script turns scene JSON and glTF files into these types and
//! writes them with postcard, the game reads them back. They are rebuilt on every build, so they
//! are no file format: they need no version and can change freely.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::material::AlphaMode;
use crate::math::{Color, Quat, Vec2, Vec3};
use crate::render::{Fog, Vertex};
use crate::scene::{Camera, SceneLight};

/// A gameplay value of a node, from the `props` of a scene or the `extras` of a glTF node.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Prop {
    /// A boolean.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    String(String),
    /// A list of values.
    List(Vec<Prop>),
}

impl Prop {
    /// The number as a float.
    pub const fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Number(number) => Some(*number as f32),
            _ => None,
        }
    }

    /// The boolean.
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// The list.
    pub fn as_list(&self) -> Option<&[Self]> {
        match self {
            Self::List(values) => Some(values),
            _ => None,
        }
    }
}

/// The gameplay values of a node by name.
pub type Props = BTreeMap<String, Prop>;

/// A place or shape for gameplay without a mesh, like a spawn point or the path of a car.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Marker {
    /// The node's position.
    Point,
    /// A circle on the XZ plane around the node.
    Circle {
        /// The radius.
        radius: f32,
    },
    /// A path through points relative to the node.
    Spline {
        /// The points.
        points: Vec<Vec3>,
    },
    /// An area on the XZ plane with corners relative to the node.
    Polygon {
        /// The corners.
        points: Vec<Vec3>,
    },
}

/// The shape a node collides with, relative to the node.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Collision {
    /// A box.
    Box {
        /// The middle.
        center: Vec3,
        /// Half the size on every axis.
        half_extents: Vec3,
    },
    /// A sphere.
    Sphere {
        /// The middle.
        center: Vec3,
        /// The radius.
        radius: f32,
    },
}

// MARK: Cooked
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CookedMaterial {
    pub(crate) lit: bool,
    pub(crate) color: Color,
    /// The asset path of the texture.
    pub(crate) texture: Option<String>,
    pub(crate) pixelated: bool,
    pub(crate) alpha: AlphaMode,
    pub(crate) double_sided: bool,
    pub(crate) fog: bool,
    pub(crate) repeat: Vec2,
}

impl Default for CookedMaterial {
    fn default() -> Self {
        Self {
            lit: true,
            color: Color::WHITE,
            texture: None,
            pixelated: false,
            alpha: AlphaMode::Opaque,
            double_sided: false,
            fog: true,
            repeat: Vec2 { x: 1.0, y: 1.0 },
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    Box { size: Vec3 },
    Plane { size: Vec2 },
    Sphere { radius: f32 },
    Cylinder { radius: f32, height: f32 },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) enum CookedCollision {
    /// A box, the size of the node's meshes when it has none.
    Box(Option<Vec3>),
    /// A sphere, around the node's meshes when it has no radius.
    Sphere(Option<f32>),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) enum CookedKind {
    Group,
    /// The asset path of a glTF model.
    Model(String),
    /// The asset path of a scene placed as a prefab.
    Scene(String),
    Shape(Shape, CookedMaterial),
    Camera(Camera),
    Light(SceneLight),
    Marker(Marker),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CookedNode {
    pub(crate) name: String,
    pub(crate) tags: Vec<String>,
    pub(crate) props: Props,
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
    pub(crate) scale: Vec3,
    pub(crate) visible: bool,
    pub(crate) collision: Option<CookedCollision>,
    pub(crate) kind: CookedKind,
    pub(crate) children: Vec<CookedNode>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CookedTerrain {
    pub(crate) size: Vec2,
    pub(crate) height: f32,
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    /// The heights from 0 to 1, row by row from -Z to +Z.
    pub(crate) heights: Vec<f32>,
    /// The asset path of the texture baked from the splat layers.
    pub(crate) texture: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub(crate) struct CookedScene {
    pub(crate) background: Option<Color>,
    pub(crate) ambient: Option<(Color, f32)>,
    pub(crate) fog: Option<Fog>,
    pub(crate) terrain: Option<CookedTerrain>,
    pub(crate) nodes: Vec<CookedNode>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CookedPrimitive {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) material: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CookedModelNode {
    pub(crate) name: String,
    pub(crate) props: Props,
    pub(crate) translation: Vec3,
    pub(crate) rotation: Quat,
    pub(crate) scale: Vec3,
    pub(crate) mesh: Option<u32>,
    pub(crate) children: Vec<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub(crate) struct CookedModel {
    pub(crate) materials: Vec<CookedMaterial>,
    pub(crate) meshes: Vec<Vec<CookedPrimitive>>,
    pub(crate) nodes: Vec<CookedModelNode>,
    pub(crate) roots: Vec<u32>,
}

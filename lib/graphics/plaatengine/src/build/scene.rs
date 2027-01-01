/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The `.scene.json` format, the only schema plaatengine defines, and its cooking. The editor reads and
//! writes it with the same types, pretty printed with a stable order for clean git diffs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Cooker;
use crate::format::{
    CookedCollision, CookedKind, CookedMaterial, CookedNode, CookedScene, Marker, Prop, Props,
    Shape,
};
use crate::material::AlphaMode;
use crate::math::{Color, Quat, Vec2, Vec3, vec2};
use crate::render::Fog;
use crate::scene::{Camera, SceneLight};

const fn is_true(value: &bool) -> bool {
    *value
}

const fn is_false(value: &bool) -> bool {
    !*value
}

const fn yes() -> bool {
    true
}

/// A scene or prefab.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SceneFile {
    /// The sky, ambient light and fog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<EnvironmentFile>,
    /// The heightmap terrain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TerrainFile>,
    /// The top nodes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<NodeFile>,
}

impl SceneFile {
    /// Parses scene JSON.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|error| error.to_string())
    }

    /// The scene as pretty printed JSON with a newline at the end.
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).expect("Scenes serialize to JSON");
        json.push('\n');
        json
    }
}

/// The sky, ambient light and fog of a scene.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct EnvironmentFile {
    /// The background color, like `#87ceeb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sky: Option<String>,
    /// The ambient light color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ambient: Option<String>,
    /// The ambient light strength.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ambient_intensity: Option<f32>,
    /// The fog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fog: Option<FogFile>,
}

/// Linear fog.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FogFile {
    /// The color.
    pub color: String,
    /// Where the fog starts.
    pub start: f32,
    /// Where everything is fog.
    pub end: f32,
}

/// A heightmap terrain.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerrainFile {
    /// The grayscale PNG heightmap, black is low.
    pub heightmap: String,
    /// The RGBA PNG splatmap with the weight of the first four layers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub splatmap: Option<String>,
    /// The size in world units.
    pub size: [f32; 2],
    /// The height of white.
    pub height: f32,
    /// The texture layers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerFile>,
}

/// A texture layer of a terrain.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LayerFile {
    /// The texture.
    pub texture: String,
    /// How often the texture repeats over the terrain.
    #[serde(default = "one")]
    pub repeat: f32,
}

const fn one() -> f32 {
    1.0
}

/// A node of a scene.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct NodeFile {
    /// The UUID, so references survive renames.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// The name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 3]>,
    /// The Euler rotation in degrees, applied in Y, X, Z order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 3]>,
    /// The scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,
    /// Whether it is drawn.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub visible: bool,
    /// The tags.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Free gameplay data.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, serde_json::Value>,
    /// A glTF model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// A scene placed as a prefab.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// A built in shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshFile>,
    /// The material of the shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<MaterialFile>,
    /// A light.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<LightFile>,
    /// A camera.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraFile>,
    /// A gameplay marker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker: Option<MarkerFile>,
    /// The collision shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collision: Option<CollisionFile>,
    /// The child nodes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<NodeFile>,
}

/// A built in shape.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub enum MeshFile {
    /// A box.
    Box {
        /// The size.
        size: [f32; 3],
    },
    /// A flat rectangle facing up.
    Plane {
        /// The width and depth.
        size: [f32; 2],
    },
    /// A sphere.
    Sphere {
        /// The radius.
        radius: f32,
    },
    /// A standing cylinder.
    Cylinder {
        /// The radius.
        radius: f32,
        /// The height.
        height: f32,
    },
}

/// How a shape looks.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct MaterialFile {
    /// The color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The texture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// Whether the texture keeps sharp pixels.
    #[serde(skip_serializing_if = "is_false")]
    pub pixelated: bool,
    /// Whether lights are ignored.
    #[serde(skip_serializing_if = "is_false")]
    pub unlit: bool,
    /// `opaque`, `cutout`, `blend` or `additive`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha: Option<String>,
    /// Whether the back faces are drawn too.
    #[serde(skip_serializing_if = "is_false")]
    pub double_sided: bool,
    /// How often the texture repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<[f32; 2]>,
}

/// A light.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LightFile {
    /// Light from far away, it shines down the node's -Z axis.
    Directional {
        /// The color.
        color: String,
        /// The strength.
        #[serde(default = "one")]
        intensity: f32,
    },
    /// Light from a point that fades out.
    Point {
        /// The color.
        color: String,
        /// The strength.
        #[serde(default = "one")]
        intensity: f32,
        /// Where the light is gone.
        range: f32,
    },
}

/// A camera, it looks down the node's -Z axis.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CameraFile {
    /// The vertical field of view in degrees.
    #[serde(default = "fov")]
    pub fov: f32,
    /// The visible height of an orthographic camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orthographic: Option<f32>,
    /// The nearest visible distance.
    #[serde(default = "near")]
    pub near: f32,
    /// The farthest visible distance.
    #[serde(default = "far")]
    pub far: f32,
}

const fn fov() -> f32 {
    60.0
}

const fn near() -> f32 {
    0.1
}

const fn far() -> f32 {
    1000.0
}

/// A gameplay marker.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MarkerFile {
    /// A point.
    Point,
    /// A circle on the XZ plane.
    Circle {
        /// The radius.
        radius: f32,
    },
    /// A path through points.
    Spline {
        /// The points.
        points: Vec<[f32; 3]>,
    },
    /// An area on the XZ plane.
    Polygon {
        /// The corners.
        points: Vec<[f32; 3]>,
    },
}

/// A collision shape, around the node's meshes when it has no size.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub enum CollisionFile {
    /// A box.
    Box {
        /// The size.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[f32; 3]>,
    },
    /// A sphere.
    Sphere {
        /// The radius.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f32>,
    },
}

// MARK: Cooking
/// Parses a CSS hex color: `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub(super) fn parse_color(color: &str) -> Result<Color, String> {
    let error = || format!("{color} is not a #rrggbb color");
    let hex = color.strip_prefix('#').ok_or_else(error)?;
    let digits = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(error)?;
    Ok(match digits[..] {
        [r, g, b] => Color::rgb(r * 17, g * 17, b * 17),
        [r1, r2, g1, g2, b1, b2] => Color::rgb(r1 << 4 | r2, g1 << 4 | g2, b1 << 4 | b2),
        [r1, r2, g1, g2, b1, b2, a1, a2] => {
            Color::rgba(r1 << 4 | r2, g1 << 4 | g2, b1 << 4 | b2, a1 << 4 | a2)
        }
        _ => return Err(error()),
    })
}

/// A JSON value as a gameplay value.
pub(super) fn json_prop(value: &serde_json::Value) -> Result<Prop, String> {
    Ok(match value {
        serde_json::Value::Bool(value) => Prop::Bool(*value),
        serde_json::Value::Number(number) => Prop::Number(number.as_f64().unwrap_or_default()),
        serde_json::Value::String(value) => Prop::String(value.clone()),
        serde_json::Value::Array(values) => {
            Prop::List(values.iter().map(json_prop).collect::<Result<_, _>>()?)
        }
        _ => {
            return Err(format!(
                "prop {value} is not a bool, number, string or list"
            ));
        }
    })
}

pub(super) fn json_props<'a>(
    values: impl Iterator<Item = (&'a String, &'a serde_json::Value)>,
) -> Result<Props, String> {
    values
        .map(|(name, value)| Ok((name.clone(), json_prop(value)?)))
        .collect()
}

fn alpha_mode(alpha: Option<&str>) -> Result<AlphaMode, String> {
    Ok(match alpha {
        None | Some("opaque") => AlphaMode::Opaque,
        Some("cutout") => AlphaMode::Cutout,
        Some("blend") => AlphaMode::Blend,
        Some("additive") => AlphaMode::Additive,
        Some(other) => return Err(format!("unknown alpha mode {other}")),
    })
}

fn points(points: &[[f32; 3]]) -> Vec<Vec3> {
    points.iter().map(|p| Vec3::from(*p)).collect()
}

pub(super) fn cook_scene(
    cooker: &Cooker<'_>,
    path: &str,
    file: &SceneFile,
) -> Result<CookedScene, String> {
    let environment = file.environment.clone().unwrap_or_default();
    Ok(CookedScene {
        background: environment.sky.as_deref().map(parse_color).transpose()?,
        ambient: match (&environment.ambient, environment.ambient_intensity) {
            (None, None) => None,
            (color, intensity) => Some((
                color.as_deref().map_or(Ok(Color::WHITE), parse_color)?,
                intensity.unwrap_or(1.0),
            )),
        },
        fog: environment
            .fog
            .as_ref()
            .map(|fog| {
                Ok::<_, String>(Fog {
                    color: parse_color(&fog.color)?,
                    start: fog.start,
                    end: fog.end,
                })
            })
            .transpose()?,
        terrain: file
            .terrain
            .as_ref()
            .map(|terrain| super::terrain::cook_terrain(cooker, path, terrain))
            .transpose()?,
        nodes: file
            .nodes
            .iter()
            .map(|node| cook_node(cooker, path, node))
            .collect::<Result<_, _>>()?,
    })
}

fn cook_node(cooker: &Cooker<'_>, path: &str, node: &NodeFile) -> Result<CookedNode, String> {
    let name = if node.name.is_empty() {
        &node.id
    } else {
        &node.name
    };
    let in_node = |error: String| format!("node {name}: {error}");
    let kinds = [
        node.model.is_some(),
        node.scene.is_some(),
        node.mesh.is_some(),
        node.light.is_some(),
        node.camera.is_some(),
        node.marker.is_some(),
    ];
    if kinds.iter().filter(|kind| **kind).count() > 1 {
        return Err(in_node(
            "has more than one of model, scene, mesh, light, camera and marker".to_string(),
        ));
    }
    let kind = if let Some(model) = &node.model {
        CookedKind::Model(cooker.resolve(path, model).map_err(in_node)?)
    } else if let Some(scene) = &node.scene {
        CookedKind::Scene(cooker.resolve(path, scene).map_err(in_node)?)
    } else if let Some(mesh) = node.mesh {
        let shape = match mesh {
            MeshFile::Box { size } => Shape::Box { size: size.into() },
            MeshFile::Plane { size } => Shape::Plane {
                size: vec2(size[0], size[1]),
            },
            MeshFile::Sphere { radius } => Shape::Sphere { radius },
            MeshFile::Cylinder { radius, height } => Shape::Cylinder { radius, height },
        };
        let material = node.material.clone().unwrap_or_default();
        CookedKind::Shape(
            shape,
            CookedMaterial {
                lit: !material.unlit,
                color: material
                    .color
                    .as_deref()
                    .map_or(Ok(Color::WHITE), parse_color)
                    .map_err(in_node)?,
                texture: material
                    .texture
                    .as_deref()
                    .map(|texture| cooker.resolve(path, texture))
                    .transpose()
                    .map_err(in_node)?,
                pixelated: material.pixelated,
                alpha: alpha_mode(material.alpha.as_deref()).map_err(in_node)?,
                double_sided: material.double_sided,
                fog: true,
                repeat: material
                    .repeat
                    .map_or(Vec2 { x: 1.0, y: 1.0 }, |r| vec2(r[0], r[1])),
            },
        )
    } else if let Some(light) = &node.light {
        CookedKind::Light(match light {
            LightFile::Directional { color, intensity } => {
                SceneLight::directional(parse_color(color).map_err(in_node)?, *intensity)
            }
            LightFile::Point {
                color,
                intensity,
                range,
            } => SceneLight::point(parse_color(color).map_err(in_node)?, *intensity, *range),
        })
    } else if let Some(camera) = node.camera {
        CookedKind::Camera(match camera.orthographic {
            Some(height) => Camera::orthographic(height, camera.near, camera.far),
            None => Camera::perspective(camera.fov, camera.near, camera.far),
        })
    } else if let Some(marker) = &node.marker {
        CookedKind::Marker(match marker {
            MarkerFile::Point => Marker::Point,
            MarkerFile::Circle { radius } => Marker::Circle { radius: *radius },
            MarkerFile::Spline { points: p } => Marker::Spline { points: points(p) },
            MarkerFile::Polygon { points: p } => Marker::Polygon { points: points(p) },
        })
    } else {
        CookedKind::Group
    };
    let rotation = node.rotation.unwrap_or_default();
    Ok(CookedNode {
        name: node.name.clone(),
        tags: node.tags.clone(),
        props: json_props(node.props.iter()).map_err(in_node)?,
        position: node.position.map_or(Vec3::ZERO, Vec3::from),
        rotation: Quat::from_euler(
            rotation[0].to_radians(),
            rotation[1].to_radians(),
            rotation[2].to_radians(),
        ),
        scale: node.scale.map_or(Vec3::ONE, Vec3::from),
        visible: node.visible,
        collision: node.collision.map(|collision| match collision {
            CollisionFile::Box { size } => CookedCollision::Box(size.map(Vec3::from)),
            CollisionFile::Sphere { radius } => CookedCollision::Sphere(radius),
        }),
        kind,
        children: node
            .children
            .iter()
            .map(|child| cook_node(cooker, path, child))
            .collect::<Result<_, _>>()?,
    })
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The scene graph: an arena of nodes with a transform, a name, tags and what they are, plus
//! the background, ambient light and fog of the whole scene.

use crate::format::{Collision, Marker, Prop, Props};
use crate::geometry::Geometry;
use crate::material::Material;
use crate::math::{Aabb, Color, Mat4, Quat, Ray, Vec2, Vec3};
use crate::render::Fog;
use crate::terrain::Terrain;

/// A handle to a node of a [`Scene`], it stays valid until the node is removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

/// How a camera projects the world.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    /// Far things look smaller, with a vertical field of view in radians.
    Perspective {
        /// The vertical field of view in radians.
        fov_y: f32,
    },
    /// Everything keeps its size, with the visible height in world units.
    Orthographic {
        /// The visible height in world units.
        height: f32,
    },
    /// A projection matrix of its own, like an oblique view; the aspect ratio is not applied.
    Custom(Mat4),
}

/// A camera, it looks down its node's -Z axis.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// How it projects the world.
    pub projection: Projection,
    /// The nearest visible distance.
    pub near: f32,
    /// The farthest visible distance.
    pub far: f32,
}

impl Camera {
    /// A perspective camera with a vertical field of view in degrees.
    pub const fn perspective(fov_y_degrees: f32, near: f32, far: f32) -> Self {
        Self {
            projection: Projection::Perspective {
                fov_y: fov_y_degrees.to_radians(),
            },
            near,
            far,
        }
    }

    /// An orthographic camera that shows a height in world units.
    pub const fn orthographic(height: f32, near: f32, far: f32) -> Self {
        Self {
            projection: Projection::Orthographic { height },
            near,
            far,
        }
    }

    /// A camera with a projection matrix of its own.
    pub const fn custom(matrix: Mat4) -> Self {
        Self {
            projection: Projection::Custom(matrix),
            near: 0.0,
            far: 1.0,
        }
    }

    /// The projection matrix for an aspect ratio of width divided by height.
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        match self.projection {
            Projection::Perspective { fov_y } => {
                Mat4::perspective(fov_y, aspect, self.near, self.far)
            }
            Projection::Orthographic { height } => {
                let (w, h) = (height * aspect * 0.5, height * 0.5);
                Mat4::orthographic(-w, w, -h, h, self.near, self.far)
            }
            Projection::Custom(matrix) => matrix,
        }
    }
}

/// A light, directional lights shine down their node's -Z axis.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum SceneLight {
    /// Light from far away, like the sun.
    Directional {
        /// The color.
        color: Color,
        /// The strength.
        intensity: f32,
    },
    /// Light from the node's position that fades out with the distance.
    Point {
        /// The color.
        color: Color,
        /// The strength.
        intensity: f32,
        /// The distance where the light is gone.
        range: f32,
    },
}

impl SceneLight {
    /// A directional light.
    pub const fn directional(color: Color, intensity: f32) -> Self {
        Self::Directional { color, intensity }
    }

    /// A point light.
    pub const fn point(color: Color, intensity: f32, range: f32) -> Self {
        Self::Point {
            color,
            intensity,
            range,
        }
    }
}

/// What a node is.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    /// Only a transform for its children.
    Group,
    /// A geometry drawn with a material.
    Mesh {
        /// The triangles.
        geometry: Geometry,
        /// How they look.
        material: Material,
    },
    /// A geometry drawn many times, each with its own transform relative to the node.
    Instanced {
        /// The triangles.
        geometry: Geometry,
        /// How they look.
        material: Material,
        /// The transform of every copy.
        instances: Vec<Mat4>,
    },
    /// A camera.
    Camera(Camera),
    /// A light.
    Light(SceneLight),
    /// A place or shape for gameplay, it is not drawn.
    Marker(Marker),
}

impl PartialEq for Geometry {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A node of a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The name that [`Scene::find`] searches.
    pub name: String,
    /// The tags that [`Scene::find_tagged`] searches.
    pub tags: Vec<String>,
    /// The position relative to the parent.
    pub position: Vec3,
    /// The rotation relative to the parent.
    pub rotation: Quat,
    /// The scale relative to the parent.
    pub scale: Vec3,
    /// Whether the node and its children are drawn.
    pub visible: bool,
    /// What the node is.
    pub kind: NodeKind,
    /// The gameplay values, read with [`Node::prop`].
    pub props: Props,
    /// The shape the node collides with, for [`Scene::raycast`] and [`Scene::collision_bounds`].
    pub collision: Option<Collision>,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    world: Mat4,
    world_visible: bool,
}

impl Node {
    const fn with_kind(kind: NodeKind) -> Self {
        Self {
            name: String::new(),
            tags: Vec::new(),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            visible: true,
            kind,
            props: Props::new(),
            collision: None,
            parent: None,
            children: Vec::new(),
            world: Mat4::IDENTITY,
            world_visible: true,
        }
    }

    /// A node with only a transform.
    pub const fn group() -> Self {
        Self::with_kind(NodeKind::Group)
    }

    /// A mesh node.
    pub const fn mesh(geometry: Geometry, material: Material) -> Self {
        Self::with_kind(NodeKind::Mesh { geometry, material })
    }

    /// A node that draws a geometry once for every transform.
    pub const fn instanced(geometry: Geometry, material: Material, instances: Vec<Mat4>) -> Self {
        Self::with_kind(NodeKind::Instanced {
            geometry,
            material,
            instances,
        })
    }

    /// A camera node.
    pub const fn camera(camera: Camera) -> Self {
        Self::with_kind(NodeKind::Camera(camera))
    }

    /// A light node.
    pub const fn light(light: SceneLight) -> Self {
        Self::with_kind(NodeKind::Light(light))
    }

    /// A marker node.
    pub const fn marker(marker: Marker) -> Self {
        Self::with_kind(NodeKind::Marker(marker))
    }

    /// The node with a collision shape.
    pub const fn with_collision(mut self, collision: Collision) -> Self {
        self.collision = Some(collision);
        self
    }

    /// A gameplay value.
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.get(name)
    }

    /// Whether the node has a tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }

    /// The node with a name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// The node with a tag.
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// The node at a position.
    pub const fn with_position(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    /// The node with a rotation.
    pub const fn with_rotation(mut self, rotation: Quat) -> Self {
        self.rotation = rotation;
        self
    }

    /// The node with a scale.
    pub const fn with_scale(mut self, scale: Vec3) -> Self {
        self.scale = scale;
        self
    }

    /// The node turned so its -Z axis points at a target, with the Y axis near up.
    pub fn looking_at(mut self, target: Vec3) -> Self {
        self.look_at(target);
        self
    }

    /// Turns the node so its -Z axis points at a target, relative to the parent.
    pub fn look_at(&mut self, target: Vec3) {
        if target != self.position {
            self.rotation = Quat::look_rotation(target - self.position, Vec3::Y);
        }
    }

    /// The transform relative to the parent.
    pub fn local_transform(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }

    /// The transform in world space, updated by [`Scene::update`] and every render.
    pub const fn world_transform(&self) -> Mat4 {
        self.world
    }

    /// The position in world space, updated by [`Scene::update`] and every render.
    pub const fn world_position(&self) -> Vec3 {
        self.world.translation()
    }

    /// The parent node.
    pub const fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    /// The child nodes.
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    pub(crate) const fn is_world_visible(&self) -> bool {
        self.world_visible
    }
}

struct Slot {
    generation: u32,
    node: Option<Node>,
}

/// The nodes of a world and the look of its background, ambient light and fog.
pub struct Scene {
    slots: Vec<Slot>,
    free: Vec<u32>,
    roots: Vec<NodeId>,
    /// The color behind everything.
    pub background: Color,
    /// The light that lights everything from every side.
    pub ambient: Color,
    /// The strength of the ambient light.
    pub ambient_intensity: f32,
    /// The fog, if any.
    pub fog: Option<Fog>,
    /// The terrain of a loaded scene, for [`Terrain::height_at`].
    pub terrain: Option<Terrain>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// An empty scene with a sky blue background and soft ambient light.
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            roots: Vec::new(),
            background: Color::hex(0x87ceeb),
            ambient: Color::WHITE,
            ambient_intensity: 0.35,
            fog: None,
            terrain: None,
        }
    }

    /// Adds a node as a child of a parent, or at the top when the parent is `None`.
    pub fn add(&mut self, parent: Option<NodeId>, mut node: Node) -> NodeId {
        node.parent = parent.filter(|parent| self.get(*parent).is_some());
        node.children.clear();
        let id = match self.free.pop() {
            Some(index) => {
                let slot = &mut self.slots[index as usize];
                slot.node = Some(node);
                NodeId {
                    index,
                    generation: slot.generation,
                }
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    node: Some(node),
                });
                NodeId {
                    index: self.slots.len() as u32 - 1,
                    generation: 0,
                }
            }
        };
        match self.get(id).and_then(|node| node.parent) {
            Some(parent) => self.node_mut(parent).children.push(id),
            None => self.roots.push(id),
        }
        let (parent_world, parent_visible) =
            self.get(id)
                .and_then(|n| n.parent)
                .map_or((Mat4::IDENTITY, true), |p| {
                    let parent = self.node(p);
                    (parent.world, parent.world_visible)
                });
        self.update_node(id, parent_world, parent_visible);
        id
    }

    /// Removes a node and its children.
    pub fn remove(&mut self, id: NodeId) {
        let Some(node) = self.get(id) else {
            return;
        };
        let (parent, children) = (node.parent, node.children.clone());
        for child in children {
            self.remove(child);
        }
        match parent {
            Some(parent) => {
                if let Some(parent) = self.get_mut(parent) {
                    parent.children.retain(|child| *child != id);
                }
            }
            None => self.roots.retain(|root| *root != id),
        }
        let slot = &mut self.slots[id.index as usize];
        slot.node = None;
        slot.generation += 1;
        self.free.push(id.index);
    }

    /// The node of a handle, if it still exists.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.slots
            .get(id.index as usize)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.node.as_ref())
    }

    /// The node of a handle to change, if it still exists.
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.slots
            .get_mut(id.index as usize)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.node.as_mut())
    }

    /// The node of a handle.
    ///
    /// # Panics
    /// When the node was removed.
    pub fn node(&self, id: NodeId) -> &Node {
        self.get(id).expect("node was removed")
    }

    /// The node of a handle to change.
    ///
    /// # Panics
    /// When the node was removed.
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.get_mut(id).expect("node was removed")
    }

    /// Every node with its handle.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.node.as_ref().map(|node| {
                (
                    NodeId {
                        index: index as u32,
                        generation: slot.generation,
                    },
                    node,
                )
            })
        })
    }

    /// The first node with a name.
    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.iter()
            .find(|(_, node)| node.name == name)
            .map(|(id, _)| id)
    }

    /// Every node with a tag.
    pub fn find_tagged<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        self.iter()
            .filter(move |(_, node)| node.has_tag(tag))
            .map(|(id, _)| id)
    }

    /// Updates the world transforms and visibility of all nodes.
    pub fn update(&mut self) {
        for root in self.roots.clone() {
            self.update_node(root, Mat4::IDENTITY, true);
        }
    }

    fn update_node(&mut self, id: NodeId, parent: Mat4, parent_visible: bool) {
        let node = self.node_mut(id);
        node.world = parent * node.local_transform();
        node.world_visible = parent_visible && node.visible;
        let (world, visible, children) = (node.world, node.world_visible, node.children.clone());
        for child in children {
            self.update_node(child, world, visible);
        }
    }

    /// The world space box around the meshes of a node and its children, empty when it has none.
    pub fn bounds(&self, id: NodeId) -> Aabb {
        let Some(node) = self.get(id) else {
            return Aabb::EMPTY;
        };
        let own = match &node.kind {
            NodeKind::Mesh { geometry, .. } => geometry.bounds().transform(&node.world),
            NodeKind::Instanced {
                geometry,
                instances,
                ..
            } => instances.iter().fold(Aabb::EMPTY, |aabb, instance| {
                aabb.union(&geometry.bounds().transform(&(node.world * *instance)))
            }),
            _ => Aabb::EMPTY,
        };
        node.children
            .iter()
            .fold(own, |aabb, child| aabb.union(&self.bounds(*child)))
    }

    /// The world space box around the collision shape of a node.
    pub fn collision_bounds(&self, id: NodeId) -> Option<Aabb> {
        let node = self.get(id)?;
        let (center, half) = match node.collision? {
            Collision::Box {
                center,
                half_extents,
            } => (center, half_extents),
            Collision::Sphere { center, radius } => (center, Vec3::splat(radius)),
        };
        Some(
            Aabb {
                min: center - half,
                max: center + half,
            }
            .transform(&node.world),
        )
    }

    /// The nearest visible node with a collision shape that a ray hits, with the distance.
    pub fn raycast(&self, ray: &Ray) -> Option<(NodeId, f32)> {
        self.iter()
            .filter(|(_, node)| node.world_visible)
            .filter_map(|(id, _)| Some((id, ray.intersect_aabb(&self.collision_bounds(id)?)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The visible nodes with a collision shape that overlap the one of a node.
    pub fn overlapping(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let bounds = self.collision_bounds(id);
        self.iter()
            .filter(move |(other, node)| *other != id && node.world_visible)
            .filter(move |(other, _)| {
                bounds
                    .zip(self.collision_bounds(*other))
                    .is_some_and(|(a, b)| a.intersects(&b))
            })
            .map(|(other, _)| other)
    }

    /// The ray from a camera through a point of a viewport, in the same units as the viewport
    /// size, for picking with the mouse.
    pub fn camera_ray(&self, camera: NodeId, point: Vec2, viewport: Vec2) -> Option<Ray> {
        let node = self.get(camera)?;
        let NodeKind::Camera(camera) = &node.kind else {
            return None;
        };
        let aspect = viewport.x / viewport.y.max(1.0);
        let inverse = (camera.projection_matrix(aspect) * node.world.inverse()).inverse();
        let ndc_x = point.x / viewport.x * 2.0 - 1.0;
        let ndc_y = 1.0 - point.y / viewport.y * 2.0;
        let near = inverse.transform_point(Vec3 {
            x: ndc_x,
            y: ndc_y,
            z: 0.0,
        });
        let far = inverse.transform_point(Vec3 {
            x: ndc_x,
            y: ndc_y,
            z: 1.0,
        });
        Some(Ray {
            origin: near,
            direction: (far - near).normalize(),
        })
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::vec3;

    #[test]
    fn children_follow_their_parent() {
        let mut scene = Scene::new();
        let parent = scene.add(None, Node::group().with_position(vec3(1.0, 0.0, 0.0)));
        let child = scene.add(
            Some(parent),
            Node::group().with_position(vec3(0.0, 2.0, 0.0)),
        );
        assert_eq!(scene.node(child).world_position(), vec3(1.0, 2.0, 0.0));
        scene.node_mut(parent).position = vec3(5.0, 0.0, 0.0);
        scene.update();
        assert_eq!(scene.node(child).world_position(), vec3(5.0, 2.0, 0.0));
    }

    #[test]
    fn removed_handles_stay_invalid_after_reuse() {
        let mut scene = Scene::new();
        let parent = scene.add(None, Node::group().with_name("parent"));
        let child = scene.add(Some(parent), Node::group());
        scene.remove(parent);
        assert!(scene.get(parent).is_none() && scene.get(child).is_none());
        let reused = scene.add(None, Node::group().with_name("new").with_tag("enemy"));
        assert!(scene.get(parent).is_none());
        assert_eq!(scene.find("new"), Some(reused));
        assert_eq!(scene.find_tagged("enemy").collect::<Vec<_>>(), [reused]);
    }

    #[test]
    fn camera_ray_goes_through_the_middle_of_the_view() {
        let mut scene = Scene::new();
        let camera = scene.add(
            None,
            Node::camera(Camera::perspective(60.0, 0.1, 100.0))
                .with_position(vec3(0.0, 5.0, 5.0))
                .looking_at(Vec3::ZERO),
        );
        let ray = scene
            .camera_ray(
                camera,
                Vec2 { x: 400.0, y: 300.0 },
                Vec2 { x: 800.0, y: 600.0 },
            )
            .unwrap_or_else(|| panic!("camera ray"));
        let hit = ray.at(ray.intersect_plane(Vec3::ZERO, Vec3::Y).unwrap_or_default());
        assert!(hit.length() < 1e-3);
    }
}

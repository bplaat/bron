/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Meshes on the CPU, with builders for the common shapes. A geometry is shared cheaply by
//! cloning, the renderer uploads it to the GPU the first time it is drawn.

use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::math::{Aabb, Color, Vec3, vec3};
use crate::render::Vertex;
use crate::shader::VertexLayout;

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

/// A unique id for a GPU resource cache.
pub(crate) fn next_id() -> usize {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub(crate) struct GeometryData {
    pub(crate) id: usize,
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) bounds: Aabb,
    /// The custom vertex data of a custom shader, instead of the vertices.
    #[cfg_attr(
        not(webgpu),
        allow(dead_code, reason = "only webgpu draws custom shaders")
    )]
    pub(crate) custom: Option<CustomVertices>,
}

/// Custom vertex data in a layout.
#[cfg_attr(
    not(webgpu),
    allow(dead_code, reason = "only webgpu draws custom shaders")
)]
pub(crate) struct CustomVertices {
    pub(crate) data: Vec<u8>,
    pub(crate) layout: VertexLayout,
}

/// Shared triangles in the one vertex format, front faces turn counterclockwise.
#[derive(Clone)]
pub struct Geometry(pub(crate) Rc<GeometryData>);

impl std::fmt::Debug for Geometry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Geometry")
            .field("vertices", &self.0.vertices.len())
            .field("indices", &self.0.indices.len())
            .finish()
    }
}

const fn vertex(position: Vec3, normal: Vec3, uv: [f32; 2]) -> Vertex {
    Vertex {
        position: position.to_array(),
        normal: normal.to_array(),
        color: Color::WHITE,
        uv,
    }
}

impl Geometry {
    /// A geometry of vertices and triangle indices.
    pub fn new(vertices: Vec<Vertex>, indices: Vec<u32>) -> Self {
        let bounds = vertices
            .iter()
            .fold(Aabb::EMPTY, |aabb, v| aabb.extend(v.position.into()));
        Self(Rc::new(GeometryData {
            id: next_id(),
            vertices,
            indices,
            bounds,
            custom: None,
        }))
    }

    /// Custom vertex data for a custom shader, in world or model space within bounds, which are
    /// used to cull it. Only webgpu draws it, see [`Shader::SUPPORTED`](crate::Shader).
    ///
    /// # Panics
    /// When the data isn't a whole number of elements of the layout.
    pub fn custom(data: Vec<u8>, layout: VertexLayout, bounds: Aabb) -> Self {
        let stride = layout.stride() as usize;
        assert!(
            stride > 0 && data.len().is_multiple_of(stride),
            "Custom vertex data is whole elements"
        );
        Self(Rc::new(GeometryData {
            id: next_id(),
            vertices: Vec::new(),
            indices: Vec::new(),
            bounds,
            custom: Some(CustomVertices { data, layout }),
        }))
    }

    /// A box with a size, centered on the origin.
    pub fn cube(size: Vec3) -> Self {
        let h = size * 0.5;
        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        for (normal, u, v) in [
            (Vec3::X, -Vec3::Z, Vec3::Y),
            (-Vec3::X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X, -Vec3::Z),
            (-Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (-Vec3::Z, -Vec3::X, Vec3::Y),
        ] {
            let base = vertices.len() as u32;
            for (su, sv, uv) in [
                (-1.0, -1.0, [0.0, 1.0]),
                (1.0, -1.0, [1.0, 1.0]),
                (1.0, 1.0, [1.0, 0.0]),
                (-1.0, 1.0, [0.0, 0.0]),
            ] {
                let p = normal + u * su + v * sv;
                vertices.push(vertex(p.mul_elements(h), normal, uv));
            }
            indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
        Self::new(vertices, indices)
    }

    /// A flat rectangle on the XZ plane facing up, centered on the origin.
    pub fn plane(width: f32, depth: f32) -> Self {
        Self::grid(width, depth, 1, 1)
    }

    /// A flat rectangle on the XZ plane facing up made of cells, so the vertex lighting of
    /// point lights shows on large floors.
    pub fn grid(width: f32, depth: f32, cells_x: u32, cells_z: u32) -> Self {
        let (cells_x, cells_z) = (cells_x.max(1), cells_z.max(1));
        let mut vertices = Vec::new();
        for z in 0..=cells_z {
            for x in 0..=cells_x {
                let (u, v) = (x as f32 / cells_x as f32, z as f32 / cells_z as f32);
                vertices.push(vertex(
                    vec3((u - 0.5) * width, 0.0, (v - 0.5) * depth),
                    Vec3::Y,
                    [u, v],
                ));
            }
        }
        let mut indices = Vec::new();
        for z in 0..cells_z {
            for x in 0..cells_x {
                let a = z * (cells_x + 1) + x;
                let b = a + cells_x + 1;
                indices.extend([a, b, b + 1, a, b + 1, a + 1]);
            }
        }
        Self::new(vertices, indices)
    }

    /// A sphere with a radius made of rings and segments.
    pub fn sphere(radius: f32, segments: u32, rings: u32) -> Self {
        let (segments, rings) = (segments.max(3), rings.max(2));
        let mut vertices = Vec::new();
        for ring in 0..=rings {
            let v = ring as f32 / rings as f32;
            let (sin_theta, cos_theta) = (v * PI).sin_cos();
            for segment in 0..=segments {
                let u = segment as f32 / segments as f32;
                let (sin_phi, cos_phi) = (u * TAU).sin_cos();
                let normal = vec3(sin_theta * sin_phi, cos_theta, sin_theta * cos_phi);
                vertices.push(vertex(normal * radius, normal, [u, v]));
            }
        }
        let mut indices = Vec::new();
        for ring in 0..rings {
            for segment in 0..segments {
                let a = ring * (segments + 1) + segment;
                let b = a + segments + 1;
                indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        Self::new(vertices, indices)
    }

    /// An upright cylinder with a radius and height, centered on the origin, with caps.
    pub fn cylinder(radius: f32, height: f32, segments: u32) -> Self {
        let segments = segments.max(3);
        let h = height * 0.5;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for segment in 0..=segments {
            let u = segment as f32 / segments as f32;
            let (sin, cos) = (u * TAU).sin_cos();
            let normal = vec3(sin, 0.0, cos);
            vertices.push(vertex(
                vec3(sin * radius, -h, cos * radius),
                normal,
                [u, 1.0],
            ));
            vertices.push(vertex(
                vec3(sin * radius, h, cos * radius),
                normal,
                [u, 0.0],
            ));
        }
        for segment in 0..segments {
            let a = segment * 2;
            indices.extend([a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
        for (y, normal) in [(h, Vec3::Y), (-h, -Vec3::Y)] {
            let center = vertices.len() as u32;
            vertices.push(vertex(vec3(0.0, y, 0.0), normal, [0.5, 0.5]));
            for segment in 0..=segments {
                let (sin, cos) = (segment as f32 / segments as f32 * TAU).sin_cos();
                vertices.push(vertex(
                    vec3(sin * radius, y, cos * radius),
                    normal,
                    [0.5 + sin * 0.5, 0.5 - cos * 0.5],
                ));
            }
            for segment in 0..segments {
                let (a, b) = (center + 1 + segment, center + 2 + segment);
                if normal.y > 0.0 {
                    indices.extend([center, a, b]);
                } else {
                    indices.extend([center, b, a]);
                }
            }
        }
        Self::new(vertices, indices)
    }

    /// The vertices.
    pub fn vertices(&self) -> &[Vertex] {
        &self.0.vertices
    }

    /// The triangle indices.
    pub fn indices(&self) -> &[u32] {
        &self.0.indices
    }

    /// The box around all vertices.
    pub fn bounds(&self) -> Aabb {
        self.0.bounds
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn assert_outward(geometry: &Geometry) {
        let center = geometry.bounds().center();
        for triangle in geometry.indices().as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| Vec3::from(geometry.vertices()[i as usize].position));
            let normal = (b - a).cross(c - a);
            if normal.length() < 1e-6 {
                continue;
            }
            assert!(normal.dot((a + b + c) / 3.0 - center) > 0.0);
        }
    }

    #[test]
    fn shapes_turn_their_front_faces_outward() {
        assert_outward(&Geometry::cube(vec3(1.0, 2.0, 3.0)));
        assert_outward(&Geometry::sphere(1.0, 12, 8));
        assert_outward(&Geometry::cylinder(1.0, 2.0, 12));
        let plane = Geometry::plane(2.0, 2.0);
        let v = plane.vertices();
        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(v[plane.indices()[i] as usize].position));
        assert!((b - a).cross(c - a).y > 0.0);
    }

    #[test]
    fn cube_has_the_size_it_was_made_with() {
        let bounds = Geometry::cube(vec3(1.0, 2.0, 3.0)).bounds();
        assert_eq!(bounds.min, vec3(-0.5, -1.0, -1.5));
        assert_eq!(bounds.max, vec3(0.5, 1.0, 1.5));
    }
}

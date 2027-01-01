/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Heightmap terrain: a grid of heights centered on the origin, its mesh and the height under a
//! point for walking on it.

use crate::geometry::Geometry;
use crate::math::{Color, Vec2, Vec3, vec3};
use crate::render::Vertex;

/// The most cells of a terrain mesh on one side, bigger heightmaps are sampled down.
const MAX_CELLS: u32 = 256;

/// A grid of heights on the XZ plane, centered on the origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    size: Vec2,
    height: f32,
    columns: u32,
    rows: u32,
    heights: Vec<f32>,
}

impl Terrain {
    /// A terrain with a size in world units, the height of the highest point, and a grid of
    /// heights from 0 to 1, row by row from -Z to +Z.
    ///
    /// # Panics
    /// When the grid is smaller than 2 by 2 or has not `columns * rows` heights.
    pub fn new(size: Vec2, height: f32, columns: u32, rows: u32, heights: Vec<f32>) -> Self {
        assert!(
            columns >= 2 && rows >= 2,
            "terrain grid needs at least 2 by 2 heights"
        );
        assert_eq!(
            heights.len(),
            (columns * rows) as usize,
            "terrain height count"
        );
        Self {
            size,
            height,
            columns,
            rows,
            heights,
        }
    }

    /// The size in world units.
    pub const fn size(&self) -> Vec2 {
        self.size
    }

    fn sample(&self, column: u32, row: u32) -> f32 {
        let (column, row) = (column.min(self.columns - 1), row.min(self.rows - 1));
        self.heights[(row * self.columns + column) as usize] * self.height
    }

    /// The grid position of a point, from 0 to the number of columns and rows minus one.
    fn grid(&self, x: f32, z: f32) -> (f32, f32) {
        (
            ((x / self.size.x + 0.5) * (self.columns - 1) as f32)
                .clamp(0.0, (self.columns - 1) as f32),
            ((z / self.size.y + 0.5) * (self.rows - 1) as f32).clamp(0.0, (self.rows - 1) as f32),
        )
    }

    /// The height under a point, between the grid points it is interpolated; outside the
    /// terrain it is the height of the nearest edge.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let (gx, gz) = self.grid(x, z);
        let (column, row) = (gx.floor() as u32, gz.floor() as u32);
        let (fx, fz) = (gx.fract(), gz.fract());
        let top = self.sample(column, row) * (1.0 - fx) + self.sample(column + 1, row) * fx;
        let bottom =
            self.sample(column, row + 1) * (1.0 - fx) + self.sample(column + 1, row + 1) * fx;
        top * (1.0 - fz) + bottom * fz
    }

    /// The up facing normal under a point.
    pub fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        let (dx, dz) = (
            self.size.x / (self.columns - 1) as f32,
            self.size.y / (self.rows - 1) as f32,
        );
        vec3(
            self.height_at(x - dx, z) - self.height_at(x + dx, z),
            2.0 * dx.min(dz),
            self.height_at(x, z - dz) - self.height_at(x, z + dz),
        )
        .normalize()
    }

    /// The mesh, with texture coordinates from 0 to 1 over the whole terrain.
    pub fn geometry(&self) -> Geometry {
        let cells_x = (self.columns - 1).min(MAX_CELLS);
        let cells_z = (self.rows - 1).min(MAX_CELLS);
        let mut vertices = Vec::with_capacity(((cells_x + 1) * (cells_z + 1)) as usize);
        for j in 0..=cells_z {
            for i in 0..=cells_x {
                let (u, v) = (i as f32 / cells_x as f32, j as f32 / cells_z as f32);
                let (x, z) = ((u - 0.5) * self.size.x, (v - 0.5) * self.size.y);
                vertices.push(Vertex {
                    position: [x, self.height_at(x, z), z],
                    normal: self.normal_at(x, z).to_array(),
                    color: Color::WHITE,
                    uv: [u, v],
                });
            }
        }
        let mut indices = Vec::with_capacity((cells_x * cells_z * 6) as usize);
        for j in 0..cells_z {
            for i in 0..cells_x {
                let a = j * (cells_x + 1) + i;
                let b = a + cells_x + 1;
                indices.extend([a, b, b + 1, a, b + 1, a + 1]);
            }
        }
        Geometry::new(vertices, indices)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::vec2;

    fn slope() -> Terrain {
        // Rises from 0 at -X to 10 at +X
        Terrain::new(vec2(10.0, 10.0), 10.0, 2, 2, vec![0.0, 1.0, 0.0, 1.0])
    }

    #[test]
    fn heights_are_interpolated_and_clamped() {
        let terrain = slope();
        assert!((terrain.height_at(0.0, 0.0) - 5.0).abs() < 1e-5);
        assert!((terrain.height_at(2.5, 3.0) - 7.5).abs() < 1e-5);
        assert!((terrain.height_at(100.0, 0.0) - 10.0).abs() < 1e-5);
    }

    #[test]
    fn normals_lean_away_from_the_slope() {
        let normal = slope().normal_at(0.0, 0.0);
        assert!(normal.x < 0.0 && normal.y > 0.0 && normal.z.abs() < 1e-5);
    }

    #[test]
    fn mesh_covers_the_size() {
        let bounds = slope().geometry().bounds();
        assert_eq!(bounds.min, vec3(-5.0, 0.0, -5.0));
        assert_eq!(bounds.max, vec3(5.0, 10.0, 5.0));
    }
}

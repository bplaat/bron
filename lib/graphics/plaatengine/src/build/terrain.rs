/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Terrain cooking: the heightmap becomes a grid of heights and the splat layers are baked into
//! one texture, so the fixed function backends draw a terrain as one textured mesh.

use super::Cooker;
use super::scene::TerrainFile;
use crate::format::CookedTerrain;
use crate::math::vec2;

/// The largest side of a baked terrain texture.
const MAX_TEXTURE: u32 = 1024;

/// Texels of the baked texture per heightmap pixel.
const TEXELS_PER_HEIGHT: u32 = 8;

struct Rgba {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Rgba {
    fn decode(cooker: &Cooker<'_>, path: &str) -> Result<Self, String> {
        let image = image::decode(&cooker.read(path)?).map_err(|e| format!("{path}: {e}"))?;
        Ok(Self {
            width: image.width(),
            height: image.height(),
            pixels: image.pixels().to_vec(),
        })
    }

    fn texel(&self, x: u32, y: u32) -> [f32; 4] {
        let i = ((y.min(self.height - 1) * self.width + x.min(self.width - 1)) * 4) as usize;
        std::array::from_fn(|c| f32::from(self.pixels[i + c]))
    }

    /// The bilinear sample at texture coordinates, repeating outside 0 to 1.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = u.rem_euclid(1.0) * self.width as f32 - 0.5;
        let y = v.rem_euclid(1.0) * self.height as f32 - 0.5;
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let wrap =
            |value: f32, size: u32| (value.floor() as i64).rem_euclid(i64::from(size)) as u32;
        let (x0, y0) = (wrap(x, self.width), wrap(y, self.height));
        let (x1, y1) = ((x0 + 1) % self.width, (y0 + 1) % self.height);
        let (a, b, c, d) = (
            self.texel(x0, y0),
            self.texel(x1, y0),
            self.texel(x0, y1),
            self.texel(x1, y1),
        );
        std::array::from_fn(|i| {
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
        })
    }
}

pub(super) fn cook_terrain(
    cooker: &Cooker<'_>,
    path: &str,
    file: &TerrainFile,
) -> Result<CookedTerrain, String> {
    let heightmap = Rgba::decode(cooker, &cooker.resolve(path, &file.heightmap)?)?;
    if heightmap.width < 2 || heightmap.height < 2 {
        return Err("the heightmap needs at least 2 by 2 pixels".to_string());
    }
    let heights = heightmap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| f32::from(pixel[0]) / 255.0)
        .collect();
    let texture = if file.layers.is_empty() {
        None
    } else {
        let texture = format!("{path}.terrain.png");
        bake(cooker, path, file, &heightmap, &texture)?;
        Some(texture)
    };
    Ok(CookedTerrain {
        size: vec2(file.size[0], file.size[1]),
        height: file.height,
        columns: heightmap.width,
        rows: heightmap.height,
        heights,
        texture,
    })
}

/// Bakes the texture layers weighted by the splatmap into one texture.
fn bake(
    cooker: &Cooker<'_>,
    path: &str,
    file: &TerrainFile,
    heightmap: &Rgba,
    output: &str,
) -> Result<(), String> {
    if file.layers.len() > 4 {
        return Err("a terrain has at most four layers, one per splatmap channel".to_string());
    }
    let splatmap = file
        .splatmap
        .as_deref()
        .map(|splat| Rgba::decode(cooker, &cooker.resolve(path, splat)?))
        .transpose()?;
    let layers = file
        .layers
        .iter()
        .map(|layer| {
            Ok((
                Rgba::decode(cooker, &cooker.resolve(path, &layer.texture)?)?,
                layer.repeat,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let width = (heightmap.width * TEXELS_PER_HEIGHT).min(MAX_TEXTURE);
    let height = (heightmap.height * TEXELS_PER_HEIGHT).min(MAX_TEXTURE);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (
                (x as f32 + 0.5) / width as f32,
                (y as f32 + 0.5) / height as f32,
            );
            let weights = splatmap.as_ref().map_or([255.0, 0.0, 0.0, 0.0], |splat| {
                splat.texel(
                    (u * splat.width as f32) as u32,
                    (v * splat.height as f32) as u32,
                )
            });
            let total: f32 = weights[..layers.len()].iter().sum();
            let mut color = [0.0; 3];
            for (i, (layer, repeat)) in layers.iter().enumerate() {
                // Without weight the first layer shows
                let weight = if total > 0.0 {
                    weights[i] / total
                } else {
                    f32::from(u8::from(i == 0))
                };
                if weight > 0.0 {
                    let texel = layer.sample(u * repeat, v * repeat);
                    for c in 0..3 {
                        color[c] += texel[c] * weight;
                    }
                }
            }
            pixels.extend(color.map(|c| c.round() as u8));
            pixels.push(255);
        }
    }
    let bitmap = image::Bitmap::new(width, height, pixels).map_err(|e| e.to_string())?;
    let png = image::encode(&bitmap, image::Format::Png).map_err(|e| e.to_string())?;
    cooker.write(output, &png)
}

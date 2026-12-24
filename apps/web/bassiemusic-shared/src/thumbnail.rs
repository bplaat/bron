/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Resizing covers to square thumbnails.

use anyhow::Result;
use image::{Bitmap, linear_to_srgb, srgb_to_linear};

/// Resize an image to a square by cropping it around its center, sharp and in linear light.
/// Transparent pixels are put on white, as JPEG only has opaque ones.
pub(crate) fn thumbnail(bitmap: &Bitmap, size: u32) -> Result<Bitmap> {
    let (width, height) = (bitmap.width(), bitmap.height());
    let crop = width.min(height);
    let columns = weights(width, crop, size);
    let rows = weights(height, crop, size);
    let stride = columns.len();

    // Shrink the rows first, so only one full row is kept in linear light
    let mut narrow = Vec::with_capacity(stride * height as usize);
    let mut linear = Vec::with_capacity(width as usize);
    for row in bitmap.data().chunks_exact(width as usize * 4) {
        linear.clear();
        linear.extend(row.as_chunks().0.iter().map(pixel_to_linear));
        for (start, weights) in &columns {
            let mut sum = [0.0; 3];
            for (pixel, weight) in linear[*start..].iter().zip(weights) {
                add_weighted(&mut sum, pixel, *weight);
            }
            narrow.push(sum);
        }
    }

    let mut data = Vec::with_capacity(stride * rows.len() * 4);
    for (start, weights) in &rows {
        let mut sums = vec![[0.0; 3]; stride];
        for (row, weight) in narrow[start * stride..].chunks_exact(stride).zip(weights) {
            for (sum, pixel) in sums.iter_mut().zip(row) {
                add_weighted(sum, pixel, *weight);
            }
        }
        for sum in sums {
            data.extend(sum.map(linear_to_srgb));
            data.push(255);
        }
    }
    Ok(Bitmap::new(size, size, data)?)
}

fn pixel_to_linear(&[r, g, b, a]: &[u8; 4]) -> [f32; 3] {
    let alpha = f32::from(a) / 255.0;
    [r, g, b].map(|color| srgb_to_linear(color) * alpha + 1.0 - alpha)
}

#[inline]
fn add_weighted(sum: &mut [f32; 3], pixel: &[f32; 3], weight: f32) {
    for (sum, color) in sum.iter_mut().zip(pixel) {
        *sum += color * weight;
    }
}

/// The first source pixel and the weights of the ones after it for every pixel along an axis,
/// when the centered part of the source with the crop length is resized
fn weights(length: u32, crop: u32, size: u32) -> Vec<(usize, Vec<f32>)> {
    let step = f64::from(crop) / f64::from(size);
    let offset = f64::from(length - crop) / 2.0;
    // The filter widens when shrinking, so every source pixel counts
    let stretch = step.max(1.0);
    let support = 2.0 * stretch;
    (0..size)
        .map(|i| {
            let center = offset + (f64::from(i) + 0.5) * step;
            let start = (center - support) as u32;
            let end = ((center + support) as u32 + 1).min(length);
            let weights = (start..end)
                .map(|x| catmull_rom((f64::from(x) + 0.5 - center) / stretch))
                .collect::<Vec<_>>();
            let total = weights.iter().sum::<f64>();
            let weights = weights.iter().map(|weight| (weight / total) as f32);
            (start as usize, weights.collect())
        })
        .collect()
}

fn catmull_rom(x: f64) -> f64 {
    match x.abs() {
        x if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
        x if x < 2.0 => ((2.5 - 0.5 * x) * x - 4.0) * x + 2.0,
        _ => 0.0,
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn bitmap(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Bitmap {
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| pixel(x, y))
            .collect();
        Bitmap::new(width, height, data).unwrap()
    }

    #[test]
    fn test_flat_images_stay_flat() {
        for (width, height) in [(300, 200), (20, 30), (1000, 1), (1, 1)] {
            let image = bitmap(width, height, |_, _| [10, 20, 30, 255]);
            let expected = bitmap(48, 48, |_, _| [10, 20, 30, 255]);
            assert!(thumbnail(&image, 48).unwrap() == expected);
        }
    }

    #[test]
    fn test_same_size_keeps_the_pixels() {
        let image = bitmap(16, 16, |x, y| [x as u8 * 16, y as u8 * 16, 99, 255]);
        assert!(thumbnail(&image, 16).unwrap() == image);
    }

    #[test]
    fn test_crops_around_the_center() {
        let color = |i| match i {
            0..32 => [255, 0, 0, 255],
            32..64 => [0, 255, 0, 255],
            _ => [0, 0, 255, 255],
        };
        for image in [
            bitmap(96, 32, |x, _| color(x)),
            bitmap(32, 96, |_, y| color(y)),
        ] {
            let image = thumbnail(&image, 8).unwrap();
            // The filter also sees a bit of the cropped sides at the edges
            assert_eq!(image.data()[(4 * 8 + 4) * 4..][..4], [0, 255, 0, 255]);
        }
    }

    #[test]
    fn test_averages_in_linear_light_on_white() {
        for dark in [[0, 0, 0, 255], [0, 0, 0, 0]] {
            let image = bitmap(64, 64, |x, y| {
                if (x + y) % 2 == 0 {
                    [255, 255, 255, 255]
                } else {
                    dark
                }
            });
            let image = thumbnail(&image, 8).unwrap();
            let expected = if dark[3] == 0 { 255 } else { 188 };
            assert_eq!(image.data()[(4 * 8 + 4) * 4], expected);
        }
    }
}

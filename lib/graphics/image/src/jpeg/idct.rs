/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use core::array;
use core::ops::{Add, Mul, Sub};

// AAN scale factors: 1 for k = 0, otherwise cos(k * PI / 16) * sqrt(2).
const AAN_SCALE: [f32; 8] = [
    1.0,
    1.387_039_8,
    1.306_563,
    1.175_875_6,
    1.0,
    0.785_694_96,
    0.541_196_1,
    0.275_899_38,
];

/// Folds the AAN scale factors and the final division by 8 into a dequantization table.
pub(super) fn idct_table(quant: &[u16; 64]) -> [f32; 64] {
    array::from_fn(|i| f32::from(quant[i]) * AAN_SCALE[i / 8] * AAN_SCALE[i % 8] / 8.0)
}

// Eight samples that the inverse DCT transforms side by side, so its arithmetic vectorizes.
#[derive(Clone, Copy)]
struct Lanes([f32; 8]);

impl Add for Lanes {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(array::from_fn(|i| self.0[i] + other.0[i]))
    }
}

impl Sub for Lanes {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self(array::from_fn(|i| self.0[i] - other.0[i]))
    }
}

impl Mul<f32> for Lanes {
    type Output = Self;
    fn mul(self, factor: f32) -> Self {
        Self(self.0.map(|value| value * factor))
    }
}

// The AAN 8-point inverse DCT butterfly, as in libjpeg's jidctflt, on eight lanes at once.
fn idct_1d(v: [Lanes; 8]) -> [Lanes; 8] {
    use core::f32::consts::SQRT_2;
    let tmp10 = v[0] + v[4];
    let tmp11 = v[0] - v[4];
    let tmp13 = v[2] + v[6];
    let tmp12 = (v[2] - v[6]) * SQRT_2 - tmp13;
    let even = [tmp10 + tmp13, tmp11 + tmp12, tmp11 - tmp12, tmp10 - tmp13];
    let z13 = v[5] + v[3];
    let z10 = v[5] - v[3];
    let z11 = v[1] + v[7];
    let z12 = v[1] - v[7];
    let tmp7 = z11 + z13;
    let tmp11 = (z11 - z13) * SQRT_2;
    let z5 = (z10 + z12) * 1.847_759;
    let tmp10 = z12 * 1.082_392_2 - z5;
    let tmp12 = z10 * -2.613_126 + z5;
    let tmp6 = tmp12 - tmp7;
    let tmp5 = tmp11 - tmp6;
    let tmp4 = tmp10 + tmp5;
    [
        even[0] + tmp7,
        even[1] + tmp6,
        even[2] + tmp5,
        even[3] - tmp4,
        even[3] + tmp4,
        even[2] - tmp5,
        even[1] - tmp6,
        even[0] - tmp7,
    ]
}

// Rounds a level-shifted sample to a byte, adding a half instead of calling `roundf`, which is a
// library call on x86 without SSE4.1. The cast saturates, which clamps it to 0..=255.
fn sample(value: f32) -> u8 {
    (value + 128.5) as u8
}

pub(super) fn idct(block: &[i32; 64], table: &[f32; 64], dest: &mut [u8], stride: usize) {
    if block[1..].iter().fold(0, |any, v| any | v) == 0 {
        let value = sample(block[0] as f32 * table[0]);
        for row in dest.chunks_mut(stride).take(8) {
            row[..8].fill(value);
        }
        return;
    }
    // With rows as lanes the first pass transforms every column at once, after a transpose the
    // second pass transforms every row.
    let (block, table) = (block.as_chunks::<8>().0, table.as_chunks::<8>().0);
    let columns = idct_1d(array::from_fn(|y| {
        Lanes(array::from_fn(|x| block[y][x] as f32 * table[y][x]))
    }));
    let rows = idct_1d(array::from_fn(|x| {
        Lanes(array::from_fn(|y| columns[y].0[x]))
    }));
    for (y, dest) in dest.chunks_mut(stride).take(8).enumerate() {
        for (x, dest) in dest[..8].iter_mut().enumerate() {
            *dest = sample(rows[x].0[y]);
        }
    }
}

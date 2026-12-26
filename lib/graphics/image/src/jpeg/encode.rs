/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec;
use alloc::vec::Vec;
use core::array;

use super::ZIGZAG;
use crate::{Bitmap, Compression, EncodeError};

const JPEG_LUMA_QUANT: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const JPEG_CHROMA_QUANT: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
struct JpegBits<'a> {
    data: &'a mut Vec<u8>,
    bits: u64,
    count: u8,
}

impl<'a> JpegBits<'a> {
    const fn new(data: &'a mut Vec<u8>) -> Self {
        Self {
            data,
            bits: 0,
            count: 0,
        }
    }

    fn write(&mut self, value: u32, count: u8) {
        self.bits = (self.bits << count) | u64::from(value);
        self.count += count;
        if self.count >= 32 {
            self.count -= 32;
            let bytes = ((self.bits >> self.count) as u32).to_be_bytes();
            // Most words contain no 0xff byte, so they skip the byte stuffing loop.
            if bytes.contains(&0xff) {
                self.push_stuffed(&bytes);
            } else {
                self.data.extend_from_slice(&bytes);
            }
        }
    }

    fn push_stuffed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.data.push(byte);
            if byte == 0xff {
                self.data.push(0);
            }
        }
    }

    fn finish(&mut self) {
        let padding = (8 - self.count % 8) % 8;
        self.write((1 << padding) - 1, padding);
        if self.count != 0 {
            let bytes = (self.bits << (64 - self.count)).to_be_bytes();
            self.push_stuffed(&bytes[..usize::from(self.count / 8)]);
            self.count = 0;
        }
    }
}

fn jpeg_huffman(lengths: &[u8; 16], values: &[u8]) -> [(u16, u8); 256] {
    let mut table = [(0, 0); 256];
    let mut code = 0u16;
    let mut offset = 0;
    for (index, &count) in lengths.iter().enumerate() {
        for &symbol in &values[offset..offset + usize::from(count)] {
            table[usize::from(symbol)] = (code, (index + 1) as u8);
            code += 1;
        }
        offset += usize::from(count);
        code <<= 1;
    }
    table
}

fn jpeg_segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) {
    out.extend_from_slice(&[0xff, marker]);
    out.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(data);
}

fn jpeg_quant(base: &[u8; 64], quality: u8) -> [u8; 64] {
    let scale = if quality < 50 {
        5000 / u32::from(quality)
    } else {
        200 - 2 * u32::from(quality)
    };
    base.map(|value| ((u32::from(value) * scale + 50) / 100).clamp(1, 255) as u8)
}

pub(super) struct JpegPlanes {
    width: usize,
    height: usize,
    stride: usize,
    rows: usize,
    y: Vec<u8>,
    cb: Vec<u8>,
    cr: Vec<u8>,
}

impl JpegPlanes {
    // Converts once to fixed-point YCbCr planes padded to whole MCUs, so blocks need no bounds
    // clamping and every sampling layout shares the conversion.
    pub(super) fn new(bitmap: &Bitmap, gray: bool) -> Self {
        let (width, height) = (bitmap.width as usize, bitmap.height as usize);
        let (stride, rows) = (width.next_multiple_of(16), height.next_multiple_of(16));
        let plane = |enabled: bool| vec![0; if enabled { stride * rows } else { 0 }];
        let (mut y, mut cb, mut cr) = (plane(true), plane(!gray), plane(!gray));
        for (index, row) in bitmap.data.chunks_exact(width * 4).enumerate() {
            let pixels = row.as_chunks::<4>().0;
            let lines = index * stride..(index + 1) * stride;
            if gray {
                // Gray pixels have equal channels, so luma is the red channel.
                for (luma, pixel) in y[lines.clone()].iter_mut().zip(pixels) {
                    *luma = pixel[0];
                }
            } else {
                for (((luma, blue), red), pixel) in y[lines.clone()]
                    .iter_mut()
                    .zip(&mut cb[lines.clone()])
                    .zip(&mut cr[lines.clone()])
                    .zip(pixels)
                {
                    let [r, g, b] = [0, 1, 2].map(|channel| i32::from(pixel[channel]));
                    *luma = ((19595 * r + 38470 * g + 7471 * b + 32768) >> 16) as u8;
                    *blue =
                        ((-11059 * r - 21709 * g + 32768 * b + (128 << 16) + 32767) >> 16) as u8;
                    *red = ((32768 * r - 27439 * g - 5329 * b + (128 << 16) + 32767) >> 16) as u8;
                }
            }
            for plane in [&mut y, &mut cb, &mut cr] {
                if let Some(line) = plane.get_mut(lines.clone()) {
                    let last = line[width - 1];
                    line[width..].fill(last);
                }
            }
        }
        for plane in [&mut y, &mut cb, &mut cr] {
            if !plane.is_empty() {
                let last = (height - 1) * stride;
                for row in height..rows {
                    plane.copy_within(last..last + stride, row * stride);
                }
            }
        }
        Self {
            width,
            height,
            stride,
            rows,
            y,
            cb,
            cr,
        }
    }

    fn downsample<const H: usize, const V: usize>(&self) -> (Vec<u8>, Vec<u8>) {
        let (count, stride) = ((H * V) as u16, self.stride / H);
        let mut sums = vec![0u16; stride];
        [&self.cb, &self.cr]
            .map(|plane| {
                let mut out = Vec::with_capacity(stride * (self.rows / V));
                for lines in plane.chunks_exact(self.stride * V) {
                    sums.fill(count / 2);
                    for line in lines.chunks_exact(self.stride) {
                        for (sum, samples) in sums.iter_mut().zip(line.as_chunks::<H>().0) {
                            *sum += samples.iter().map(|&value| u16::from(value)).sum::<u16>();
                        }
                    }
                    out.extend(sums.iter().map(|&sum| (sum / count) as u8));
                }
                out
            })
            .into()
    }

    pub(super) fn blocks(&self, h: usize, v: usize, tables: &JpegTables) -> Vec<[i16; 64]> {
        let gray = self.cb.is_empty();
        let chroma = match (h, v) {
            _ if gray => None,
            (2, 2) => Some(self.downsample::<2, 2>()),
            (2, 1) => Some(self.downsample::<2, 1>()),
            (1, 2) => Some(self.downsample::<1, 2>()),
            _ => None,
        };
        let (cb, cr) = chroma
            .as_ref()
            .map_or((&self.cb[..], &self.cr[..]), |(cb, cr)| (&cb[..], &cr[..]));
        let per_mcu = if gray { 1 } else { h * v + 2 };
        let mcus = self.width.div_ceil(h * 8) * self.height.div_ceil(v * 8);
        let mut blocks = Vec::with_capacity(mcus * per_mcu);
        for y in (0..self.height).step_by(v * 8) {
            for x in (0..self.width).step_by(h * 8) {
                for by in 0..v {
                    for bx in 0..h {
                        let block = &self.y[(y + by * 8) * self.stride + x + bx * 8..];
                        blocks.push(jpeg_fdct(block, self.stride, &tables.luma));
                    }
                }
                if !gray {
                    let stride = self.stride / h;
                    for plane in [cb, cr] {
                        let block = &plane[y / v * stride + x / h..];
                        blocks.push(jpeg_fdct(block, stride, &tables.chroma));
                    }
                }
            }
        }
        blocks
    }
}

// The Arai-Agui-Nakajima DCT needs 5 multiplications; its output scale is folded into the
// quantizer reciprocals.
fn jpeg_aan(d: [f32; 8]) -> [f32; 8] {
    let (tmp0, tmp7) = (d[0] + d[7], d[0] - d[7]);
    let (tmp1, tmp6) = (d[1] + d[6], d[1] - d[6]);
    let (tmp2, tmp5) = (d[2] + d[5], d[2] - d[5]);
    let (tmp3, tmp4) = (d[3] + d[4], d[3] - d[4]);
    let (tmp10, tmp13) = (tmp0 + tmp3, tmp0 - tmp3);
    let (tmp11, tmp12) = (tmp1 + tmp2, tmp1 - tmp2);
    let z1 = (tmp12 + tmp13) * core::f32::consts::FRAC_1_SQRT_2;
    let (odd10, odd11, odd12) = (tmp4 + tmp5, tmp5 + tmp6, tmp6 + tmp7);
    let z5 = (odd10 - odd12) * 0.382_683_43;
    let z2 = odd10 * 0.541_196_1 + z5;
    let z4 = odd12 * 1.306_563 + z5;
    let z3 = odd11 * core::f32::consts::FRAC_1_SQRT_2;
    let (z11, z13) = (tmp7 + z3, tmp7 - z3);
    [
        tmp10 + tmp11,
        z11 + z4,
        tmp13 + z1,
        z13 - z2,
        tmp10 - tmp11,
        z13 + z2,
        tmp13 - z1,
        z11 - z4,
    ]
}

fn jpeg_fdct(plane: &[u8], stride: usize, scale: &[f32; 64]) -> [i16; 64] {
    let mut data = [[0.0f32; 8]; 8];
    for (y, row) in data.iter_mut().enumerate() {
        let samples = &plane[y * stride..y * stride + 8];
        *row = jpeg_aan(array::from_fn(|x| f32::from(samples[x]) - 128.0));
    }
    for x in 0..8 {
        let column = jpeg_aan(array::from_fn(|y| data[y][x]));
        for (row, value) in data.iter_mut().zip(column) {
            row[x] = value;
        }
    }
    // Rounds away from zero without a library call.
    array::from_fn(|index| {
        let value = data[index / 8][index % 8] * scale[index];
        (value + 0.5f32.copysign(value)) as i16
    })
}

fn jpeg_amplitude(value: i16) -> (u8, u16) {
    if value == 0 {
        return (0, 0);
    }
    let magnitude = value.unsigned_abs();
    let size = 16 - magnitude.leading_zeros() as u8;
    let bits = if value < 0 {
        (i32::from(value) - 1) as u16 & ((1 << size) - 1)
    } else {
        value as u16
    };
    (size, bits)
}

const JPEG_UNZIGZAG: [u8; 64] = {
    let mut table = [0; 64];
    let mut index = 0;
    while index < 64 {
        table[ZIGZAG[index]] = index as u8;
        index += 1;
    }
    table
};

// Nonzero AC coefficients become a zigzag-ordered bit mask, so zero runs need no scanning.
fn jpeg_block_symbols(
    block: &[i16; 64],
    previous: &mut i16,
    mut emit: impl FnMut(bool, usize, u16, u8),
) {
    let difference = block[0] - *previous;
    *previous = block[0];
    let (size, value) = jpeg_amplitude(difference.clamp(-2047, 2047));
    emit(true, size as usize, value, size);
    let mut natural = block
        .iter()
        .enumerate()
        .fold(0u64, |mask, (index, &value)| {
            mask | u64::from(value != 0) << index
        })
        & !1;
    let mut mask = 0u64;
    while natural != 0 {
        mask |= 1 << JPEG_UNZIGZAG[natural.trailing_zeros() as usize];
        natural &= natural - 1;
    }
    let mut last = 0;
    while mask != 0 {
        let index = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        let mut zeros = index - last - 1;
        last = index;
        while zeros >= 16 {
            emit(false, 0xf0, 0, 0);
            zeros -= 16;
        }
        let (size, amplitude) = jpeg_amplitude(block[ZIGZAG[index]].clamp(-1023, 1023));
        emit(false, (zeros << 4) | usize::from(size), amplitude, size);
    }
    if last != 63 {
        emit(false, 0, 0, 0);
    }
}

pub(super) struct JpegOptimizedHuffman {
    pub(super) lengths: [u8; 16],
    pub(super) values: Vec<u8>,
    pub(super) codes: [(u16, u8); 256],
}

fn jpeg_least_frequency(frequencies: &[u32; 257], exclude: usize) -> Option<usize> {
    frequencies
        .iter()
        .enumerate()
        .filter(|&(index, &count)| index != exclude && count != 0)
        .min_by_key(|&(index, &count)| (count, usize::MAX - index))
        .map(|(index, _)| index)
}

pub(super) fn jpeg_optimized_huffman(mut frequencies: [u32; 257]) -> JpegOptimizedHuffman {
    frequencies[256] = 1;
    let mut links = [-1i16; 257];
    let mut sizes = [0u8; 257];
    while let Some(first) = jpeg_least_frequency(&frequencies, usize::MAX) {
        let Some(second) = jpeg_least_frequency(&frequencies, first) else {
            break;
        };
        frequencies[first] += frequencies[second];
        frequencies[second] = 0;
        for root in [first, second] {
            let mut node = root;
            loop {
                sizes[node] += 1;
                if links[node] < 0 {
                    break;
                }
                node = links[node] as usize;
            }
            if root == first {
                links[node] = second as i16;
            }
        }
    }

    let mut counts = [0u16; 257];
    for &size in &sizes {
        if size != 0 {
            counts[size as usize] += 1;
        }
    }
    for size in (17..counts.len()).rev() {
        while counts[size] != 0 {
            let shorter = (1..size - 1)
                .rev()
                .find(|&index| counts[index] != 0)
                .expect("Huffman tree has a shorter code");
            counts[size] -= 2;
            counts[size - 1] += 1;
            counts[shorter + 1] += 2;
            counts[shorter] -= 1;
        }
    }
    let longest = (1..=16)
        .rev()
        .find(|&index| counts[index] != 0)
        .expect("Huffman tree has a code");
    counts[longest] -= 1; // Remove the pseudo-symbol reserved to avoid all-ones codes.

    let lengths = array::from_fn(|index| counts[index + 1] as u8);
    let mut values = Vec::new();
    for size in 1..sizes.len() {
        for (symbol, &actual) in sizes[..256].iter().enumerate() {
            if actual as usize == size {
                values.push(symbol as u8);
            }
        }
    }
    let codes = jpeg_huffman(&lengths, &values);
    JpegOptimizedHuffman {
        lengths,
        values,
        codes,
    }
}

pub(crate) fn encode(
    bitmap: &Bitmap,
    quality: u8,
    compression: Compression,
) -> Result<Vec<u8>, EncodeError> {
    if !(1..=100).contains(&quality) {
        return Err(EncodeError::InvalidQuality);
    }
    let width = u16::try_from(bitmap.width).map_err(|_| EncodeError::InvalidDimensions)?;
    let height = u16::try_from(bitmap.height).map_err(|_| EncodeError::InvalidDimensions)?;
    let pixels = bitmap.data.as_chunks::<4>().0;
    if !crate::encoder::is_opaque(pixels, 255) {
        return Err(EncodeError::AlphaUnsupported);
    }
    let gray = pixels
        .iter()
        .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]);
    // JPEG is always lossy, so no compression only skips chroma subsampling
    let samplings: &[(usize, usize)] = match (gray, compression) {
        (true, _) | (false, Compression::None) => &[(1, 1)],
        (false, Compression::Normal) => &[(2, 2)],
        (false, Compression::Max) => &[(2, 2), (2, 1), (1, 2), (1, 1)],
    };
    let tables = JpegTables::new(quality);
    let planes = JpegPlanes::new(bitmap, gray);
    let mut best: Option<Vec<u8>> = None;
    for &(h, v) in samplings {
        let blocks = planes.blocks(h, v, &tables);
        let candidate = jpeg_write(width, height, gray, (h, v), &tables, &blocks);
        if best
            .as_ref()
            .is_none_or(|best| candidate.len() < best.len())
        {
            best = Some(candidate);
        }
    }
    Ok(best.expect("JPEG has a sampling layout"))
}

pub(super) struct JpegTables {
    quant: [[u8; 64]; 2],
    luma: [f32; 64],
    chroma: [f32; 64],
}

impl JpegTables {
    pub(super) fn new(quality: u8) -> Self {
        let quant = [
            jpeg_quant(&JPEG_LUMA_QUANT, quality),
            jpeg_quant(&JPEG_CHROMA_QUANT, quality),
        ];
        const AAN: [f32; 8] = [
            1.0,
            1.387_039_8,
            1.306_563,
            1.175_875_6,
            1.0,
            0.785_694_96,
            0.541_196_1,
            0.275_899_38,
        ];
        let reciprocals = |quant: &[u8; 64]| {
            array::from_fn(|index| {
                1.0 / (f32::from(quant[index]) * AAN[index / 8] * AAN[index % 8] * 8.0)
            })
        };
        Self {
            luma: reciprocals(&quant[0]),
            chroma: reciprocals(&quant[1]),
            quant,
        }
    }
}

// Visits each symbol with its Huffman table index: luma DC, chroma DC, luma AC, chroma AC.
fn jpeg_symbols(
    blocks: &[[i16; 64]],
    gray: bool,
    (h, v): (usize, usize),
    mut emit: impl FnMut(usize, usize, u16, u8),
) {
    let per_mcu = if gray { 1 } else { h * v + 2 };
    let mut previous = [0i16; 3];
    for (index, block) in blocks.iter().enumerate() {
        let component = (index % per_mcu).saturating_sub(h * v - 1);
        let chroma = usize::from(component != 0);
        jpeg_block_symbols(
            block,
            &mut previous[component],
            |is_dc, symbol, bits, size| {
                emit(if is_dc { chroma } else { 2 + chroma }, symbol, bits, size);
            },
        );
    }
}

fn jpeg_optimized_tables(
    blocks: &[[i16; 64]],
    gray: bool,
    sampling: (usize, usize),
) -> [JpegOptimizedHuffman; 4] {
    let mut frequencies = [[0u32; 257]; 4];
    jpeg_symbols(blocks, gray, sampling, |table, symbol, _, _| {
        frequencies[table][symbol] += 1;
    });
    array::from_fn(|index| {
        if frequencies[index].iter().all(|&count| count == 0) {
            frequencies[index][0] = 1;
        }
        jpeg_optimized_huffman(frequencies[index])
    })
}

pub(super) fn jpeg_write(
    width: u16,
    height: u16,
    gray: bool,
    (h, v): (usize, usize),
    tables: &JpegTables,
    blocks: &[[i16; 64]],
) -> Vec<u8> {
    // Tables built for the image are never larger than the Annex K examples: they
    // give frequent symbols short codes and list only the symbols that occur.
    let huffman = jpeg_optimized_tables(blocks, gray, (h, v));
    let components = if gray { 1 } else { 3 };
    let mut out = Vec::with_capacity((blocks.len() * 16 + 1024).min(1024 * 1024));
    out.extend_from_slice(&[0xff, 0xd8]);
    jpeg_segment(&mut out, 0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let mut dqt = [0u8; 130];
    for (index, table) in tables
        .quant
        .iter()
        .take(if gray { 1 } else { 2 })
        .enumerate()
    {
        let start = index * 65;
        dqt[start] = index as u8;
        for (i, &natural) in ZIGZAG.iter().enumerate() {
            dqt[start + i + 1] = table[natural];
        }
    }
    jpeg_segment(&mut out, 0xdb, &dqt[..if gray { 65 } else { 130 }]);
    let mut sof = [0u8; 15];
    sof[0] = 8;
    sof[1..3].copy_from_slice(&height.to_be_bytes());
    sof[3..5].copy_from_slice(&width.to_be_bytes());
    sof[5] = components;
    for component in 0..components {
        sof[6 + usize::from(component) * 3..][..3].copy_from_slice(&[
            component + 1,
            if component == 0 {
                (h as u8) << 4 | v as u8
            } else {
                0x11
            },
            u8::from(component != 0),
        ]);
    }
    jpeg_segment(&mut out, 0xc0, &sof[..6 + usize::from(components) * 3]);
    for (index, (id, table)) in [0x00, 0x01, 0x10, 0x11]
        .into_iter()
        .zip(&huffman)
        .enumerate()
    {
        if gray && index % 2 == 1 {
            continue;
        }
        let (lengths, values) = (&table.lengths, &table.values[..]);
        let mut dht = [0u8; 179];
        dht[0] = id;
        dht[1..17].copy_from_slice(lengths);
        dht[17..17 + values.len()].copy_from_slice(values);
        jpeg_segment(&mut out, 0xc4, &dht[..17 + values.len()]);
    }
    let mut sos = [0u8; 10];
    sos[0] = components;
    for component in 0..components {
        sos[1 + usize::from(component) * 2..][..2]
            .copy_from_slice(&[component + 1, if component == 0 { 0 } else { 0x11 }]);
    }
    let sos_tail = 1 + usize::from(components) * 2;
    sos[sos_tail..sos_tail + 3].copy_from_slice(&[0, 63, 0]);
    jpeg_segment(&mut out, 0xda, &sos[..sos_tail + 3]);
    let mut bits = JpegBits::new(&mut out);
    jpeg_symbols(blocks, gray, (h, v), |table, symbol, amplitude, size| {
        let (code, count) = huffman[table].codes[symbol];
        bits.write(u32::from(code) << size | u32::from(amplitude), count + size);
    });
    bits.finish();
    out.extend_from_slice(&[0xff, 0xd9]);
    out
}

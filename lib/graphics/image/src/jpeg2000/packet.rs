/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;

use super::arithmetic::decode_codeblock;
use super::codestream::{Coding, Component, Header, Quantization};
use super::wavelet::{floor, inverse_wavelet_line};
use crate::{Budget, DecodeError, Result};

struct Packet<'a> {
    bytes: &'a [u8],
    position: usize,
    left: u8,
    current: u8,
    previous: u8,
}
impl<'a> Packet<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            position: 0,
            left: 0,
            current: 0,
            previous: 0,
        }
    }
    fn bit(&mut self) -> Result<bool> {
        if self.left == 0 {
            self.current = *self
                .bytes
                .get(self.position)
                .ok_or(DecodeError::InvalidData)?;
            self.position += 1;
            self.left = if self.previous == 255 { 7 } else { 8 };
            if self.left == 7 && self.current & 128 != 0 {
                return Err(DecodeError::InvalidData);
            }
            self.previous = self.current;
        }
        self.left -= 1;
        Ok((self.current >> self.left) & 1 != 0)
    }
    fn bits(&mut self, count: usize) -> Result<usize> {
        if count > 31 {
            return Err(DecodeError::ImageTooLarge);
        }
        let mut value = 0;
        for _ in 0..count {
            value = value * 2 + usize::from(self.bit()?);
        }
        Ok(value)
    }
    const fn align(&mut self) -> Result<()> {
        if self.left == 0 && self.previous == 255 {
            self.position += 1;
            if self.position > self.bytes.len() {
                return Err(DecodeError::InvalidData);
            }
        }
        self.left = 0;
        self.previous = 0;
        Ok(())
    }
}
#[derive(Clone, Default)]
struct Node {
    low: usize,
    known: bool,
}
struct TagTree {
    widths: Vec<usize>,
    levels: Vec<Vec<Node>>,
}
impl TagTree {
    fn new(mut width: usize, mut height: usize, budget: &mut Budget) -> Result<Self> {
        let mut levels = Vec::new();
        let mut widths = Vec::new();
        loop {
            widths.push(width);
            levels.push(budget.zeroed(width * height)?);
            if width == 1 && height == 1 {
                break;
            }
            width = width.div_ceil(2);
            height = height.div_ceil(2);
        }
        Ok(Self { widths, levels })
    }
    fn included(
        &mut self,
        x: usize,
        y: usize,
        threshold: usize,
        bits: &mut Packet<'_>,
    ) -> Result<bool> {
        let mut low = 0;
        let mut result = false;
        for level in (0..self.levels.len()).rev() {
            let index = (y >> level) * self.widths[level] + (x >> level);
            let node = &mut self.levels[level][index];
            node.low = node.low.max(low);
            while node.low < threshold && !node.known {
                if bits.bit()? {
                    node.known = true;
                } else {
                    node.low += 1;
                }
            }
            low = node.low;
            result = node.known && node.low < threshold;
        }
        Ok(result)
    }
}

#[derive(Clone, Default)]
pub(super) struct Segment {
    pub(super) passes: usize,
    pub(super) data: Vec<u8>,
}

// The first lazy segment has ten passes; subsequent raw and MQ segments alternate.
const fn segment_passes(style: u8, start: usize) -> usize {
    if style & 4 != 0 {
        1
    } else if style & 1 != 0 {
        if start == 0 {
            10
        } else if (start - 10).is_multiple_of(3) {
            2
        } else {
            1
        }
    } else {
        109
    }
}

#[derive(Clone, Default)]
struct Block {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    passes: usize,
    zero: usize,
    lblock: usize,
    segments: Vec<Segment>,
}
struct Precinct {
    columns: usize,
    blocks: Vec<Block>,
    inclusion: Option<TagTree>,
    zero: Option<TagTree>,
}
struct Band {
    orientation: usize,
    x0: usize,
    y0: usize,
    width: usize,
    height: usize,
    precincts: Vec<Precinct>,
}
fn precinct(
    bounds: (usize, usize, usize, usize),
    origin: (usize, usize),
    block_size: (usize, usize),
    budget: &mut Budget,
) -> Result<Precinct> {
    let (x0, y0, x1, y1) = bounds;
    let (bw, bh) = block_size;
    let columns = if x1 <= x0 {
        0
    } else {
        (x1 - 1) / bw - x0 / bw + 1
    };
    let rows = if y1 <= y0 {
        0
    } else {
        (y1 - 1) / bh - y0 / bh + 1
    };
    let mut blocks = budget.zeroed::<Block>(columns * rows)?;
    for (i, block) in blocks.iter_mut().enumerate() {
        let left = ((x0 / bw + i % columns) * bw).max(x0);
        let top = ((y0 / bh + i / columns) * bh).max(y0);
        let right = ((x0 / bw + i % columns + 1) * bw).min(x1);
        let bottom = ((y0 / bh + i / columns + 1) * bh).min(y1);
        *block = Block {
            x: left - origin.0,
            y: top - origin.1,
            width: right - left,
            height: bottom - top,
            lblock: 3,
            ..Block::default()
        };
    }
    let (inclusion, zero) = if blocks.is_empty() {
        (None, None)
    } else {
        (
            Some(TagTree::new(columns, rows, budget)?),
            Some(TagTree::new(columns, rows, budget)?),
        )
    };
    Ok(Precinct {
        columns,
        blocks,
        inclusion,
        zero,
    })
}
const fn ceil_offset(value: usize, offset: usize, divisor: usize) -> usize {
    if value >= offset {
        (value - offset).div_ceil(divisor)
    } else {
        0
    }
}
struct Resolution {
    bands: Vec<Band>,
    x0: usize,
    y0: usize,
    width: usize,
    height: usize,
    positions: Vec<(usize, usize)>,
}
fn resolutions(
    component: &Component,
    bounds: (usize, usize, usize, usize),
    default: &Coding,
    budget: &mut Budget,
) -> Result<Vec<Resolution>> {
    let coding = component.coding.as_ref().unwrap_or(default);
    let (x0, y0, x1, y1) = (
        bounds.0.div_ceil(component.dx),
        bounds.1.div_ceil(component.dy),
        bounds.2.div_ceil(component.dx),
        bounds.3.div_ceil(component.dy),
    );
    let mut out = Vec::new();
    for resolution in 0..=coding.levels {
        let scale = 1usize
            .checked_shl((coding.levels - resolution) as u32)
            .ok_or(DecodeError::ImageTooLarge)?;
        let rx0 = x0.div_ceil(scale);
        let ry0 = y0.div_ceil(scale);
        let rx1 = x1.div_ceil(scale);
        let ry1 = y1.div_ceil(scale);
        let (px, py) = coding
            .precincts
            .get(resolution)
            .copied()
            .ok_or(DecodeError::InvalidHeader)?;
        let (pw, ph) = (1usize << px, 1usize << py);
        let (pc0, pr0) = (rx0 / pw, ry0 / ph);
        let columns = if rx1 == rx0 {
            0
        } else {
            rx1.div_ceil(pw) - pc0
        };
        let rows = if ry1 == ry0 {
            0
        } else {
            ry1.div_ceil(ph) - pr0
        };
        let mut positions = budget.zeroed::<(usize, usize)>(columns * rows)?;
        for (i, position) in positions.iter_mut().enumerate() {
            *position = (
                ((pc0 + i % columns) * pw * scale * component.dx).max(bounds.0),
                ((pr0 + i / columns) * ph * scale * component.dy).max(bounds.1),
            );
        }
        let mut bands = Vec::new();
        for orientation in if resolution == 0 { 0..1 } else { 1..4 } {
            let (bx0, by0, bx1, by1, bpw, bph) = if resolution == 0 {
                (rx0, ry0, rx1, ry1, pw, ph)
            } else {
                let ox = if orientation & 1 != 0 { scale } else { 0 };
                let oy = if orientation & 2 != 0 { scale } else { 0 };
                (
                    ceil_offset(x0, ox, scale * 2),
                    ceil_offset(y0, oy, scale * 2),
                    ceil_offset(x1, ox, scale * 2),
                    ceil_offset(y1, oy, scale * 2),
                    pw / 2,
                    ph / 2,
                )
            };
            let mut precincts = Vec::new();
            budget.claim(columns * rows * size_of::<Precinct>())?;
            for i in 0..columns * rows {
                let (left, top) = ((pc0 + i % columns) * bpw, (pr0 + i / columns) * bph);
                precincts.push(precinct(
                    (
                        left.max(bx0),
                        top.max(by0),
                        (left + bpw).min(bx1),
                        (top + bph).min(by1),
                    ),
                    (bx0, by0),
                    (coding.width.min(bpw), coding.height.min(bph)),
                    budget,
                )?);
            }
            bands.push(Band {
                orientation,
                x0: bx0,
                y0: by0,
                width: bx1 - bx0,
                height: by1 - by0,
                precincts,
            });
        }
        out.push(Resolution {
            bands,
            x0: rx0,
            y0: ry0,
            width: rx1 - rx0,
            height: ry1 - ry0,
            positions,
        });
    }
    Ok(out)
}
struct PacketData<'a> {
    body: &'a [u8],
    headers: Option<&'a [u8]>,
}

fn read_packet(
    resolution: &mut Resolution,
    precinct_index: usize,
    style: u8,
    layer: usize,
    data: &mut PacketData<'_>,
    flags: u8,
    budget: &mut Budget,
) -> Result<()> {
    let body = data.body;
    let start = if flags & 2 != 0 {
        if body.len() < 6 || body.get(..4) != Some(&[0xff, 0x91, 0, 4]) {
            return Err(DecodeError::InvalidData);
        }
        6
    } else {
        0
    };
    let headers = match data.headers {
        Some(headers) => headers,
        None => body.get(start..).ok_or(DecodeError::InvalidData)?,
    };
    let mut bits = Packet::new(headers);
    let present = bits.bit()?;
    let mut lengths = Vec::new();
    if present {
        for (band_index, band) in resolution.bands.iter_mut().enumerate() {
            let precinct = &mut band.precincts[precinct_index];
            for (index, block) in precinct.blocks.iter_mut().enumerate() {
                let included = if block.passes == 0 {
                    precinct
                        .inclusion
                        .as_mut()
                        .expect("nonempty band")
                        .included(
                            index % precinct.columns,
                            index / precinct.columns,
                            layer + 1,
                            &mut bits,
                        )?
                } else {
                    bits.bit()?
                };
                if !included {
                    continue;
                }
                if block.passes == 0 {
                    let mut zero = 0;
                    while !precinct.zero.as_mut().expect("nonempty band").included(
                        index % precinct.columns,
                        index / precinct.columns,
                        zero + 1,
                        &mut bits,
                    )? {
                        zero += 1;
                        if zero > 38 {
                            return Err(DecodeError::InvalidData);
                        }
                    }
                    block.zero = zero;
                }
                let passes = if !bits.bit()? {
                    1
                } else if !bits.bit()? {
                    2
                } else {
                    let n = bits.bits(2)?;
                    if n < 3 {
                        3 + n
                    } else {
                        let n = bits.bits(5)?;
                        if n < 31 { 6 + n } else { 37 + bits.bits(7)? }
                    }
                };
                while bits.bit()? {
                    block.lblock += 1;
                    if block.lblock > 31 {
                        return Err(DecodeError::ImageTooLarge);
                    }
                }
                let mut pending = passes;
                while pending > 0 {
                    let start = block.passes - block.segments.last().map_or(0, |s| s.passes);
                    if block
                        .segments
                        .last()
                        .is_none_or(|s| s.passes == segment_passes(style, start))
                    {
                        budget.claim(size_of::<Segment>())?;
                        block.segments.push(Segment::default());
                    }
                    let segment = block.segments.last_mut().expect("segment added");
                    let start = block.passes - segment.passes;
                    let n = pending.min(segment_passes(style, start) - segment.passes);
                    let length = bits.bits(block.lblock + n.ilog2() as usize)?;
                    segment.passes += n;
                    block.passes += n;
                    pending -= n;
                    if block.passes > 114 {
                        return Err(DecodeError::InvalidData);
                    }
                    lengths.push((band_index, index, block.segments.len() - 1, length));
                }
            }
        }
    }
    bits.align()?;
    let mut header_end = bits.position;
    if flags & 4 != 0 {
        if headers.get(header_end..header_end + 2) != Some(&[0xff, 0x92]) {
            return Err(DecodeError::InvalidData);
        }
        header_end += 2;
    }
    let mut offset = if data.headers.is_some() {
        data.headers = Some(&headers[header_end..]);
        start
    } else {
        start + header_end
    };
    for (band_index, index, segment, length) in lengths {
        let block = &mut resolution.bands[band_index].precincts[precinct_index].blocks[index];
        let end = offset
            .checked_add(length)
            .ok_or(DecodeError::ImageTooLarge)?;
        let bytes = body.get(offset..end).ok_or(DecodeError::InvalidData)?;
        budget.claim(length)?;
        let data = &mut block.segments[segment].data;
        data.try_reserve_exact(length)
            .map_err(|_| DecodeError::ImageTooLarge)?;
        data.extend_from_slice(bytes);
        offset = end;
    }
    data.body = &body[offset..];
    Ok(())
}

pub(super) fn tile_data(
    header: &Header,
    body: &[u8],
    headers: Option<&[u8]>,
    bounds: (usize, usize, usize, usize),
    budget: &mut Budget,
) -> Result<Vec<Vec<f64>>> {
    let allocated = budget.used;
    let mut components = Vec::new();
    for component in &header.components {
        components.push(resolutions(component, bounds, &header.coding, budget)?);
    }
    let capacity = components
        .iter()
        .flat_map(|c| c.iter())
        .try_fold(0usize, |sum, r| {
            r.positions
                .len()
                .checked_mul(header.layers)
                .and_then(|n| sum.checked_add(n))
        })
        .ok_or(DecodeError::ImageTooLarge)?;
    let mut packets = budget.zeroed::<(usize, usize, usize, usize, usize, usize)>(capacity)?;
    let mut next = 0;
    for (c, component) in components.iter().enumerate() {
        for (r, resolution) in component.iter().enumerate() {
            for (p, &(x, y)) in resolution.positions.iter().enumerate() {
                for layer in 0..header.layers {
                    packets[next] = (c, r, p, layer, x.max(bounds.0), y.max(bounds.1));
                    next += 1;
                }
            }
        }
    }
    if header.progression > 4 {
        return Err(DecodeError::UnsupportedFeature);
    }
    if !header.changes.is_empty()
        && packets.iter().any(|&(c, r, _, l, _, _)| {
            !header.changes.iter().any(|change| change.includes(c, r, l))
        })
    {
        return Err(DecodeError::InvalidData);
    }
    packets.sort_unstable_by_key(|&(c, r, p, l, x, y)| {
        let (index, order) = header
            .changes
            .iter()
            .enumerate()
            .find(|(_, change)| change.includes(c, r, l))
            .map_or((0, header.progression), |(i, change)| (i, change.order));
        let key = match order {
            0 => (l, r, c, p, 0),
            1 => (r, l, c, p, 0),
            2 => (r, y, x, c, l),
            3 => (y, x, c, r, l),
            _ => (c, y, x, r, l),
        };
        (index, key)
    });
    let mut data = PacketData { body, headers };
    for (c, resolution, precinct, layer, _, _) in packets {
        let style = header.components[c]
            .coding
            .as_ref()
            .unwrap_or(&header.coding)
            .style;
        read_packet(
            &mut components[c][resolution],
            precinct,
            style,
            layer,
            &mut data,
            header.flags,
            budget,
        )?;
    }
    if !data.body.is_empty() || data.headers.is_some_and(|headers| !headers.is_empty()) {
        return Err(DecodeError::InvalidData);
    }
    let mut decoded = Vec::new();
    for (c, resolutions) in components.iter().enumerate() {
        decoded.push(reconstruct(
            resolutions,
            &header.components[c],
            &header.coding,
            &header.quant,
            budget,
        )?);
    }
    if header.mct && decoded.len() >= 3 {
        if decoded[..3].iter().any(|p| p.len() != decoded[0].len()) {
            return Err(DecodeError::UnsupportedFeature);
        }
        let reversible = header.components[0]
            .coding
            .as_ref()
            .unwrap_or(&header.coding)
            .reversible;
        // Zipped planes and a choice made once per tile let the transform vectorize.
        let [y, u, v, ..] = &mut decoded[..] else {
            unreachable!("three components were checked")
        };
        let samples = y.iter_mut().zip(u.iter_mut().zip(v.iter_mut()));
        if reversible {
            for (y, (u, v)) in samples {
                let g = *y - floor((*u + *v) * 0.25);
                (*y, *u, *v) = (*v + g, g, *u + g);
            }
        } else {
            for (y, (u, v)) in samples {
                (*y, *u, *v) = (
                    *y + 1.402 * *v,
                    *y - 0.344_13 * *u - 0.714_14 * *v,
                    *y + 1.772 * *u,
                );
            }
        }
    }
    for (component, values) in header.components.iter().zip(&mut decoded) {
        let shift = (1u64 << (component.precision - 1)) as f64;
        let max = ((1u64 << component.precision) - 1) as f64;
        for value in values {
            *value = (*value + shift).clamp(0.0, max);
        }
    }
    drop(components);
    budget.used = allocated
        + decoded
            .iter()
            .map(|plane| plane.len() * size_of::<f64>())
            .sum::<usize>();
    Ok(decoded)
}

fn reconstruct(
    resolutions: &[Resolution],
    component: &Component,
    default: &Coding,
    default_quant: &Quantization,
    budget: &mut Budget,
) -> Result<Vec<f64>> {
    let coding = component.coding.as_ref().unwrap_or(default);
    let quant = component.quant.as_ref().unwrap_or(default_quant);
    let mut output = Vec::new();
    let mut previous_width = 0;
    let mut previous_x0 = 0;
    let mut previous_y0 = 0;
    for (r, resolution) in resolutions.iter().enumerate() {
        let mut bands = Vec::new();
        for band in &resolution.bands {
            let index = if r == 0 {
                0
            } else {
                1 + (r - 1) * 3 + band.orientation - 1
            };
            let (mut exponent, mantissa) = *quant
                .steps
                .get(if quant.style == 1 { 0 } else { index })
                .ok_or(DecodeError::InvalidData)?;
            if quant.style == 1 && r > 0 {
                exponent = exponent
                    .checked_sub(r - 1)
                    .ok_or(DecodeError::InvalidData)?;
            }
            let planes = quant
                .guard
                .checked_add(exponent)
                .and_then(|n| n.checked_add(component.roi))
                .and_then(|n| n.checked_sub(1))
                .ok_or(DecodeError::InvalidData)?;
            let gain = if band.orientation == 0 {
                0
            } else if band.orientation == 3 {
                2
            } else {
                1
            };
            let power = component.precision as i32 + gain - exponent as i32;
            let step = if coding.reversible {
                1.0
            } else {
                let factor = if power >= 0 {
                    (1u64
                        .checked_shl(power as u32)
                        .ok_or(DecodeError::ImageTooLarge)?) as f64
                } else {
                    1.0 / (1u64
                        .checked_shl((-power) as u32)
                        .ok_or(DecodeError::ImageTooLarge)?) as f64
                };
                factor * (1.0 + mantissa as f64 / 2048.0)
            };
            let mut coefficients = budget.zeroed::<f64>(band.width * band.height)?;
            for block in band.precincts.iter().flat_map(|precinct| &precinct.blocks) {
                if block.passes == 0 {
                    continue;
                }
                let values = decode_codeblock(
                    &block.segments,
                    (block.width, block.height),
                    planes
                        .checked_sub(block.zero)
                        .ok_or(DecodeError::InvalidData)?,
                    block.passes,
                    band.orientation,
                    coding.style,
                    budget,
                )?;
                for y in 0..block.height {
                    for x in 0..block.width {
                        let mut value = values[y * block.width + x];
                        if coding.reversible {
                            value = (value as i64) as f64;
                        }
                        if component.roi > 0 {
                            if component.roi > 38 {
                                return Err(DecodeError::UnsupportedFeature);
                            }
                            let scale = (1u64 << component.roi) as f64;
                            if value.abs() >= scale {
                                value = (value / scale) as i64 as f64;
                            }
                        }
                        coefficients[(block.y + y) * band.width + block.x + x] = value * step;
                    }
                }
                budget.release(values);
            }
            bands.push(coefficients);
        }
        if r == 0 {
            output = bands.remove(0);
        } else {
            let mut expanded = budget.zeroed::<f64>(resolution.width * resolution.height)?;
            for y in 0..resolution.height {
                for x in 0..resolution.width {
                    let gx = resolution.x0 + x;
                    let gy = resolution.y0 + y;
                    let orientation = (gx & 1) | ((gy & 1) << 1);
                    expanded[y * resolution.width + x] = if orientation == 0 {
                        *output
                            .get((gy / 2 - previous_y0) * previous_width + gx / 2 - previous_x0)
                            .ok_or(DecodeError::InvalidData)?
                    } else {
                        let band = &resolution.bands[orientation - 1];
                        *bands[orientation - 1]
                            .get((gy / 2 - band.y0) * band.width + gx / 2 - band.x0)
                            .ok_or(DecodeError::InvalidData)?
                    };
                }
            }
            if resolution.width == 0 || resolution.height == 0 {
                budget.release(output);
                for band in bands {
                    budget.release(band);
                }
                output = expanded;
                previous_width = resolution.width;
                previous_x0 = resolution.x0;
                previous_y0 = resolution.y0;
                continue;
            }
            for row in expanded.chunks_exact_mut(resolution.width) {
                inverse_wavelet_line(row, resolution.x0, coding.reversible);
            }
            let mut column = budget.zeroed::<f64>(resolution.height)?;
            for x in 0..resolution.width {
                for y in 0..resolution.height {
                    column[y] = expanded[y * resolution.width + x];
                }
                inverse_wavelet_line(&mut column, resolution.y0, coding.reversible);
                for y in 0..resolution.height {
                    expanded[y * resolution.width + x] = column[y];
                }
            }
            budget.release(column);
            budget.release(output);
            for band in bands {
                budget.release(band);
            }
            output = expanded;
        }
        previous_width = resolution.width;
        previous_x0 = resolution.x0;
        previous_y0 = resolution.y0;
    }
    Ok(output)
}

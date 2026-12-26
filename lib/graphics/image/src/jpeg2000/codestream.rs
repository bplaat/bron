/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;

use super::packet::tile_data;
use crate::{Budget, DecodeError, Result, pixel_len};

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pub(super) position: usize,
}
impl<'a> Reader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    pub(super) fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(count)
            .ok_or(DecodeError::ImageTooLarge)?;
        let out = self
            .bytes
            .get(self.position..end)
            .ok_or(DecodeError::InvalidData)?;
        self.position = end;
        Ok(out)
    }
    pub(super) fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn word(&mut self) -> Result<usize> {
        Ok(usize::from(u16::from_be_bytes(
            self.take(2)?.try_into().expect("two bytes"),
        )))
    }
    fn long(&mut self) -> Result<usize> {
        usize::try_from(u32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
        .map_err(|_| DecodeError::ImageTooLarge)
    }
    fn segment(&mut self) -> Result<(usize, &'a [u8])> {
        let marker = self.word()?;
        let length = self
            .word()?
            .checked_sub(2)
            .ok_or(DecodeError::InvalidData)?;
        Ok((marker, self.take(length)?))
    }
}

#[derive(Clone, Default)]
struct PackedHeaders<'a> {
    segments: Vec<(u8, &'a [u8])>,
}

impl<'a> PackedHeaders<'a> {
    fn push(&mut self, data: &'a [u8], budget: &mut Budget) -> Result<()> {
        let (&index, bytes) = data.split_first().ok_or(DecodeError::InvalidData)?;
        if bytes.is_empty() || self.segments.iter().any(|&(i, _)| i == index) {
            return Err(DecodeError::InvalidData);
        }
        budget.claim(size_of::<(u8, &[u8])>())?;
        self.segments.push((index, bytes));
        Ok(())
    }

    fn finish(mut self, budget: &mut Budget) -> Result<Option<Vec<u8>>> {
        if self.segments.is_empty() {
            return Ok(None);
        }
        self.segments.sort_unstable_by_key(|&(i, _)| i);
        let length = self.segments.iter().try_fold(0usize, |sum, &(_, data)| {
            sum.checked_add(data.len())
                .ok_or(DecodeError::ImageTooLarge)
        })?;
        let mut bytes = budget.zeroed::<u8>(length)?;
        let mut offset = 0;
        for &(_, data) in &self.segments {
            bytes[offset..offset + data.len()].copy_from_slice(data);
            offset += data.len();
        }
        budget.used -= self.segments.len() * size_of::<(u8, &[u8])>();
        Ok(Some(bytes))
    }
}

fn append_headers(bytes: &mut Vec<u8>, data: &[u8], budget: &mut Budget) -> Result<()> {
    budget.claim(data.len())?;
    bytes
        .try_reserve_exact(data.len())
        .map_err(|_| DecodeError::ImageTooLarge)?;
    bytes.extend_from_slice(data);
    Ok(())
}

#[derive(Clone, PartialEq)]
pub(super) struct Coding {
    pub(super) levels: usize,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) style: u8,
    pub(super) reversible: bool,
    pub(super) precincts: Vec<(usize, usize)>,
}
impl Default for Coding {
    fn default() -> Self {
        Self {
            levels: 0,
            width: 64,
            height: 64,
            style: 0,
            reversible: true,
            precincts: alloc::vec![(15, 15)],
        }
    }
}
#[derive(Clone, Default, PartialEq)]
pub(super) struct Quantization {
    pub(super) guard: usize,
    pub(super) style: u8,
    pub(super) steps: Vec<(usize, usize)>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Component {
    pub(super) precision: usize,
    pub(super) dx: usize,
    pub(super) dy: usize,
    pub(super) coding: Option<Coding>,
    pub(super) quant: Option<Quantization>,
    pub(super) roi: usize,
}
#[derive(Clone, PartialEq)]
pub(super) struct Progression {
    resolutions: core::ops::Range<usize>,
    components: core::ops::Range<usize>,
    layers: usize,
    pub(super) order: u8,
}

impl Progression {
    pub(super) fn includes(&self, component: usize, resolution: usize, layer: usize) -> bool {
        self.components.contains(&component)
            && self.resolutions.contains(&resolution)
            && layer < self.layers
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Header {
    pub(super) components: Vec<Component>,
    pub(super) coding: Coding,
    pub(super) quant: Quantization,
    pub(super) layers: usize,
    pub(super) progression: u8,
    pub(super) changes: Vec<Progression>,
    pub(super) mct: bool,
    pub(super) flags: u8,
}

pub(super) struct Decoded {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) planes: Vec<Vec<f64>>,
    pub(super) precision: Vec<usize>,
    pub(super) subsampled: bool,
    pub(super) origin: (usize, usize),
    pub(super) sampling: Vec<(usize, usize)>,
}

fn coding(data: &[u8], component: bool) -> Result<(Coding, usize, u8, bool, u8)> {
    let mut r = Reader::new(data);
    let flags = r.byte()?;
    let (progression, layers, mct) = if component {
        (0, 1, false)
    } else {
        (r.byte()?, r.word()?, r.byte()? != 0)
    };
    let levels = usize::from(r.byte()?);
    let w = usize::from(r.byte()?) + 2;
    let h = usize::from(r.byte()?) + 2;
    let style = r.byte()?;
    let transform = r.byte()?;
    if levels > 32
        || w > 10
        || h > 10
        || w + h > 12
        || transform > 1
        || style & 0xc0 != 0
        || layers == 0
    {
        return Err(DecodeError::InvalidHeader);
    }
    let mut precincts = Vec::new();
    for resolution in 0..=levels {
        let value = if flags & 1 != 0 { r.byte()? } else { 255 };
        let size = (usize::from(value & 15), usize::from(value >> 4));
        if resolution != 0 && (size.0 == 0 || size.1 == 0) {
            return Err(DecodeError::InvalidHeader);
        }
        precincts.push(size);
    }
    Ok((
        Coding {
            levels,
            width: 1 << w,
            height: 1 << h,
            style,
            reversible: transform == 1,
            precincts,
        },
        layers,
        progression,
        mct,
        flags,
    ))
}
fn quantization(data: &[u8]) -> Result<Quantization> {
    let mut r = Reader::new(data);
    let flags = r.byte()?;
    let style = flags & 31;
    if style > 2 {
        return Err(DecodeError::UnsupportedFeature);
    }
    let mut steps = Vec::new();
    while r.position < data.len() {
        let step = if style == 0 {
            (usize::from(r.byte()?) >> 3, 0)
        } else {
            let v = r.word()?;
            (v >> 11, v & 2047)
        };
        steps.push(step);
    }
    if steps.is_empty() || style == 1 && steps.len() != 1 {
        return Err(DecodeError::InvalidData);
    }
    Ok(Quantization {
        guard: usize::from(flags >> 5),
        style,
        steps,
    })
}
fn component_index(r: &mut Reader<'_>, count: usize) -> Result<usize> {
    let index = if count < 257 {
        usize::from(r.byte()?)
    } else {
        r.word()?
    };
    if index >= count {
        return Err(DecodeError::InvalidData);
    }
    Ok(index)
}
fn update(header: &mut Header, marker: usize, data: &[u8], budget: &mut Budget) -> Result<()> {
    match marker {
        0xff52 => {
            let (c, l, p, m, f) = coding(data, false)?;
            header.coding = c;
            header.layers = l;
            header.progression = p;
            header.mct = m;
            header.flags = f;
        }
        0xff53 => {
            let mut r = Reader::new(data);
            let index = component_index(&mut r, header.components.len())?;
            header.components[index].coding = Some(coding(&data[r.position..], true)?.0);
        }
        0xff5c => header.quant = quantization(data)?,
        0xff5d => {
            let mut r = Reader::new(data);
            let index = component_index(&mut r, header.components.len())?;
            header.components[index].quant = Some(quantization(&data[r.position..])?);
        }
        0xff5e => {
            let mut r = Reader::new(data);
            let index = component_index(&mut r, header.components.len())?;
            if r.byte()? != 0 {
                return Err(DecodeError::UnsupportedFeature);
            }
            header.components[index].roi = usize::from(r.byte()?);
        }
        0xff5f => {
            let record_size = if header.components.len() < 257 { 7 } else { 9 };
            if data.is_empty() || !data.len().is_multiple_of(record_size) {
                return Err(DecodeError::InvalidData);
            }
            let count = data.len() / record_size;
            budget.claim(count * size_of::<Progression>())?;
            header
                .changes
                .try_reserve_exact(count)
                .map_err(|_| DecodeError::ImageTooLarge)?;
            let mut r = Reader::new(data);
            while r.position < data.len() {
                let resolution = usize::from(r.byte()?);
                let component = component_index(&mut r, header.components.len())?;
                let layers = r.word()?;
                let end_resolution = usize::from(r.byte()?);
                let end_component = if header.components.len() < 257 {
                    let value = usize::from(r.byte()?);
                    if value == 0 { 256 } else { value }
                } else {
                    r.word()?
                };
                let order = r.byte()?;
                if resolution >= end_resolution
                    || end_resolution > 33
                    || component >= end_component
                    || end_component > header.components.len()
                    || layers == 0
                    || order > 4
                {
                    return Err(DecodeError::InvalidData);
                }
                header.changes.push(Progression {
                    resolutions: resolution..end_resolution,
                    components: component..end_component,
                    layers,
                    order,
                });
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn decode_codestream(data: &[u8], budget: &mut Budget) -> Result<Decoded> {
    let mut r = Reader::new(data);
    if r.word()? != 0xff4f {
        return Err(DecodeError::InvalidHeader);
    }
    let (marker, siz) = r.segment()?;
    if marker != 0xff51 {
        return Err(DecodeError::InvalidHeader);
    }
    let mut s = Reader::new(siz);
    s.word()?;
    let width = s.long()?;
    let height = s.long()?;
    let x0 = s.long()?;
    let y0 = s.long()?;
    let tw = s.long()?;
    let th = s.long()?;
    let tx0 = s.long()?;
    let ty0 = s.long()?;
    let count = s.word()?;
    if width <= x0
        || height <= y0
        || tw == 0
        || th == 0
        || tx0 > x0
        || ty0 > y0
        || x0.saturating_sub(tx0) >= tw
        || y0.saturating_sub(ty0) >= th
        || count == 0
        || count > 16
    {
        return Err(DecodeError::InvalidHeader);
    }
    pixel_len((width - x0) as u32, (height - y0) as u32)?;
    let mut components = Vec::new();
    for _ in 0..count {
        let p = s.byte()?;
        let dx = usize::from(s.byte()?);
        let dy = usize::from(s.byte()?);
        if dx == 0 || dy == 0 || p & 127 > 37 {
            return Err(DecodeError::InvalidHeader);
        }
        components.push(Component {
            precision: usize::from(p & 127) + 1,
            dx,
            dy,
            coding: None,
            quant: None,
            roi: 0,
        });
    }
    let mut header = Header {
        components,
        coding: Coding::default(),
        quant: Quantization::default(),
        layers: 1,
        progression: 0,
        changes: Vec::new(),
        mct: false,
        flags: 0,
    };
    let mut packed = PackedHeaders::default();
    while r.bytes.get(r.position..r.position + 2) != Some(&[0xff, 0x90]) {
        let (marker, segment) = r.segment()?;
        if marker == 0xff60 {
            packed.push(segment, budget)?;
        } else if marker == 0xff61 {
            return Err(DecodeError::InvalidData);
        } else {
            update(&mut header, marker, segment, budget)?;
        }
    }
    let packed = packed.finish(budget)?;
    let mut ppm = packed.as_ref().map(|bytes| Reader::new(bytes));
    let columns = (width - tx0).div_ceil(tw);
    let rows = (height - ty0).div_ceil(th);
    let single_tile = columns == 1 && rows == 1;
    let mut planes = Vec::new();
    if !single_tile {
        for component in &header.components {
            let cw = width.div_ceil(component.dx) - x0.div_ceil(component.dx);
            let ch = height.div_ceil(component.dy) - y0.div_ceil(component.dy);
            planes.push(budget.zeroed::<f64>(cw * ch)?);
        }
    }
    #[derive(Clone, Default)]
    struct Tile<'a> {
        header: Option<Header>,
        bodies: Vec<&'a [u8]>,
        next: usize,
        count: Option<usize>,
        packed: Option<Vec<u8>>,
        ppt: PackedHeaders<'a>,
    }
    let mut tiles = budget.zeroed::<Tile<'_>>(
        columns
            .checked_mul(rows)
            .ok_or(DecodeError::ImageTooLarge)?,
    )?;
    let mut finished = false;
    while r.position < data.len() {
        let start = r.position;
        let marker = r.word()?;
        if marker == 0xffd9 {
            finished = true;
            break;
        }
        if marker != 0xff90 {
            return Err(DecodeError::InvalidData);
        }
        if r.word()? != 10 {
            return Err(DecodeError::InvalidData);
        }
        let tile = r.word()?;
        let length = r.long()?;
        let part = r.byte()?;
        let parts = r.byte()?;
        let state = tiles.get_mut(tile).ok_or(DecodeError::InvalidData)?;
        if usize::from(part) != state.next
            || state.count.is_some_and(|count| {
                state.next >= count || parts != 0 && usize::from(parts) != count
            })
            || parts != 0 && part >= parts
        {
            return Err(DecodeError::InvalidData);
        }
        if parts != 0 {
            state.count = Some(usize::from(parts));
        }
        state.next += 1;
        let end = if length == 0 {
            data.len().checked_sub(2).ok_or(DecodeError::InvalidData)?
        } else {
            start
                .checked_add(length)
                .ok_or(DecodeError::ImageTooLarge)?
        };
        let mut tile_header = state.header.clone().unwrap_or_else(|| header.clone());
        while r.bytes.get(r.position..r.position + 2) != Some(&[0xff, 0x93]) {
            let (marker, segment) = r.segment()?;
            if marker == 0xff61 && ppm.is_none() {
                state.ppt.push(segment, budget)?;
            } else if matches!(marker, 0xff60 | 0xff61) {
                return Err(DecodeError::InvalidData);
            } else {
                update(&mut tile_header, marker, segment, budget)?;
            }
        }
        r.word()?;
        if end < r.position {
            return Err(DecodeError::InvalidData);
        }
        let body = r.take(end - r.position)?;
        if let Some(ppm) = &mut ppm {
            let length = ppm.long()?;
            let headers = ppm.take(length)?;
            append_headers(state.packed.get_or_insert_with(Vec::new), headers, budget)?;
        }
        if state
            .header
            .as_ref()
            .is_some_and(|previous| previous != &tile_header)
        {
            return Err(DecodeError::UnsupportedFeature);
        }
        state.header = Some(tile_header);
        budget.claim(size_of::<&[u8]>())?;
        state.bodies.push(body);
    }
    if !finished
        || ppm.is_some_and(|ppm| ppm.position != ppm.bytes.len())
        || tiles
            .iter()
            .any(|tile| tile.header.is_none() || tile.count.is_some_and(|count| tile.next != count))
    {
        return Err(DecodeError::InvalidData);
    }
    for (tile, mut state) in tiles.into_iter().enumerate() {
        let ppt = core::mem::take(&mut state.ppt).finish(budget)?;
        let tile_header = state.header.as_ref().ok_or(DecodeError::InvalidData)?;
        let allocated = budget.used;
        let mut joined = Vec::new();
        let body = if state.bodies.len() == 1 {
            state.bodies[0]
        } else {
            let length = state
                .bodies
                .iter()
                .try_fold(0usize, |sum, body| sum.checked_add(body.len()))
                .ok_or(DecodeError::ImageTooLarge)?;
            joined = budget.zeroed::<u8>(length)?;
            let mut at = 0;
            for body in &state.bodies {
                joined[at..at + body.len()].copy_from_slice(body);
                at += body.len();
            }
            &joined
        };
        let (left, top) = (
            (tx0 + (tile % columns) * tw).max(x0),
            (ty0 + (tile / columns) * th).max(y0),
        );
        let right = (tx0 + (tile % columns + 1) * tw).min(width);
        let bottom = (ty0 + (tile / columns + 1) * th).min(height);
        let decoded = tile_data(
            tile_header,
            body,
            state.packed.as_deref().or(ppt.as_deref()),
            (left, top, right, bottom),
            budget,
        )?;
        if single_tile {
            // The tile already spans the image; retain its planes without a copy.
            planes = decoded;
            budget.release(joined);
            if let Some(ppt) = ppt {
                budget.release(ppt);
            }
            continue;
        }
        for c in 0..count {
            let component = &header.components[c];
            let cx0 = left.div_ceil(component.dx);
            let cy0 = top.div_ceil(component.dy);
            let cw = right.div_ceil(component.dx) - cx0;
            let ch = bottom.div_ceil(component.dy) - cy0;
            let origin_x = x0.div_ceil(component.dx);
            let origin_y = y0.div_ceil(component.dy);
            let stride = width.div_ceil(component.dx) - origin_x;
            if decoded[c].len() != cw * ch {
                return Err(DecodeError::InvalidData);
            }
            for y in 0..ch {
                let start = (cy0 + y - origin_y) * stride + cx0 - origin_x;
                planes[c][start..start + cw].copy_from_slice(&decoded[c][y * cw..(y + 1) * cw]);
            }
        }
        drop(decoded);
        drop(joined);
        budget.used = allocated;
    }
    Ok(Decoded {
        width: width - x0,
        height: height - y0,
        planes,
        origin: (x0, y0),
        sampling: header.components.iter().map(|c| (c.dx, c.dy)).collect(),
        precision: header.components.iter().map(|c| c.precision).collect(),
        subsampled: !header.mct
            && header.components.len() == 3
            && header.components[1..]
                .iter()
                .any(|c| c.dx > header.components[0].dx || c.dy > header.components[0].dy),
    })
}

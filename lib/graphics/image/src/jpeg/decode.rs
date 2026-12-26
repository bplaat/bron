/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;
use core::{array, mem};

use super::ZIGZAG;
use super::idct::{idct, idct_table};
use crate::color::{ADOBE_RGB, ColorModel, Curve, Transform};
use crate::metadata::{
    ASCII, COLOR_SPACE, EXIF_DIRECTORY, ExifData, INTEROPERABILITY_DIRECTORY, decimal, list_exif,
    list_icc, list_xmp, orient, text,
};
use crate::{
    Budget, DecodeError, Format, Image, Metadata, MetadataGroup, Reader, Result, pixel_len, roundf,
    truncf,
};

// Codes up to this length decode with a single table lookup.
const LOOKUP_BITS: u32 = 9;

// MARK: Decoder
pub(super) struct Huffman {
    first: [u32; 17],
    count: [u32; 17],
    offset: [usize; 17],
    values: [u8; 256],
    // Code length in the high byte and symbol in the low byte; zero marks longer codes.
    lookup: [u16; 1 << LOOKUP_BITS],
}

impl Huffman {
    pub(super) fn read(r: &mut Reader<'_>) -> Result<Self> {
        // Store canonical-code ranges by bit length for direct symbol lookup while decoding.
        let counts = r.take(16)?;
        let mut first = [0; 17];
        let mut count = [0; 17];
        let mut offset = [0; 17];
        let mut code = 0;
        let mut total = 0;
        for len in 1..=16 {
            first[len] = code;
            count[len] = u32::from(counts[len - 1]);
            offset[len] = total;
            total += count[len] as usize;
            code += count[len];
            // JPEG reserves the all-ones code for entropy padding.
            if code >= 1 << len {
                return Err(DecodeError::InvalidData);
            }
            code <<= 1;
        }
        if total == 0 || total > 256 {
            return Err(DecodeError::InvalidData);
        }
        let mut values = [0; 256];
        values[..total].copy_from_slice(r.take(total)?);
        let mut lookup = [0; 1 << LOOKUP_BITS];
        for len in 1..=LOOKUP_BITS as usize {
            let spread = LOOKUP_BITS as usize - len;
            for i in 0..count[len] {
                let entry = (len as u16) << 8 | u16::from(values[offset[len] + i as usize]);
                let start = ((first[len] + i) as usize) << spread;
                lookup[start..start + (1 << spread)].fill(entry);
            }
        }
        Ok(Self {
            first,
            count,
            offset,
            values,
            lookup,
        })
    }

    pub(super) fn symbol(&self, bits: &mut Bits<'_, '_>) -> Result<u8> {
        if bits.count < 16 {
            bits.fill();
        }
        let entry = self.lookup[(bits.acc >> (64 - LOOKUP_BITS)) as usize];
        let len = u32::from(entry >> 8);
        if entry != 0 && len <= bits.count {
            bits.consume(len);
            return Ok(entry as u8);
        }
        for len in LOOKUP_BITS as usize + 1..=16 {
            if len as u32 > bits.count {
                break;
            }
            let delta = ((bits.acc >> (64 - len)) as u32).wrapping_sub(self.first[len]);
            if delta < self.count[len] {
                bits.consume(len as u32);
                return Ok(self.values[self.offset[len] + delta as usize]);
            }
        }
        Err(DecodeError::InvalidData)
    }
}

/// An MSB-first entropy bit reader that removes byte stuffing and stops before markers.
pub(super) struct Bits<'a, 'b> {
    r: &'b mut Reader<'a>,
    acc: u64,
    count: u32,
}

impl<'a, 'b> Bits<'a, 'b> {
    pub(super) const fn new(r: &'b mut Reader<'a>) -> Self {
        Self {
            r,
            acc: 0,
            count: 0,
        }
    }

    fn fill(&mut self) {
        // JPEG escapes literal 0xff entropy bytes with a zero byte.
        while self.count <= 56 {
            let Some(&byte) = self.r.data.get(self.r.pos) else {
                return;
            };
            if byte == 0xff {
                if self.r.data.get(self.r.pos + 1) != Some(&0) {
                    return;
                }
                self.r.pos += 2;
            } else {
                self.r.pos += 1;
            }
            self.acc |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    const fn consume(&mut self, count: u32) {
        self.acc <<= count;
        self.count -= count;
    }

    fn get(&mut self, count: u8) -> Result<u32> {
        let count = u32::from(count);
        if count == 0 {
            return Ok(0);
        }
        if self.count < count {
            self.fill();
            if self.count < count {
                return Err(DecodeError::InvalidData);
            }
        }
        let value = (self.acc >> (64 - count)) as u32;
        self.consume(count);
        Ok(value)
    }

    fn signed(&mut self, size: u8) -> Result<i32> {
        if size == 0 {
            return Ok(0);
        }
        let value = self.get(size)? as i32;
        Ok(if value < 1 << (size - 1) {
            value + 1 - (1 << size)
        } else {
            value
        })
    }

    pub(super) const fn align(&mut self) -> Result<()> {
        // Only the one-bit padding of the current byte may remain before the next marker.
        let padding = self.count % 8;
        if self.count >= 8 || (padding != 0 && self.acc >> (64 - padding) != (1 << padding) - 1) {
            return Err(DecodeError::InvalidData);
        }
        self.acc = 0;
        self.count = 0;
        Ok(())
    }
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant_id: usize,
    blocks_w: usize,
    blocks_h: usize,
    actual_w: usize,
    actual_h: usize,
    coefficients: Vec<i32>,
    quant: Option<[u16; 64]>,
    approximation: [i8; 64],
}

/// A bilinear tap between two neighboring samples, weighted in 1/256 steps.
#[derive(Clone, Copy)]
struct Tap {
    near: usize,
    far: usize,
    weight: u32,
}

impl Tap {
    // Centers output samples on the component grid, matching libjpeg's fancy upsampling at 2x.
    fn table(len: usize, factor: usize, max: usize, budget: &mut Budget) -> Result<Vec<Self>> {
        budget.claim(len * size_of::<Self>())?;
        let last = (len * factor).div_ceil(max) - 1;
        Ok((0..len)
            .map(|i| {
                let position = ((i as f32 + 0.5) * factor as f32 / max as f32 - 0.5).max(0.0);
                let near = (position as usize).min(last);
                Self {
                    near,
                    far: (near + 1).min(last),
                    weight: roundf((position - truncf(position)) * 256.0) as u32,
                }
            })
            .collect())
    }
}

/// Upsamples one subsampled component plane to full-resolution rows.
struct Upsampler {
    columns: Vec<Tap>,
    rows: Vec<Tap>,
    double: bool,
    blend: Vec<u16>,
    output: Vec<u8>,
}

impl Upsampler {
    fn new(
        c: &Component,
        width: usize,
        height: usize,
        max: (usize, usize),
        budget: &mut Budget,
    ) -> Result<Self> {
        let double = c.h * 2 == max.0;
        Ok(Self {
            columns: if double {
                Vec::new()
            } else {
                Tap::table(width, c.h, max.0, budget)?
            },
            rows: Tap::table(height, c.v, max.1, budget)?,
            double,
            blend: budget.zeroed((width * c.h).div_ceil(max.0))?,
            output: budget.zeroed(width)?,
        })
    }

    fn row(&mut self, plane: &[u8], stride: usize, y: usize) -> &[u8] {
        let Tap { near, far, weight } = self.rows[y];
        let len = self.blend.len();
        let top = &plane[near * stride..][..len];
        let bottom = &plane[far * stride..][..len];
        let weight = weight as u16;
        for ((blend, &top), &bottom) in self.blend.iter_mut().zip(top).zip(bottom) {
            *blend = u16::from(top) * (256 - weight) + u16::from(bottom) * weight;
        }
        if self.double {
            // Output pairs straddle each sample with fixed 3/4 and 1/4 taps; edges repeat.
            let blend = &self.blend;
            let last = len - 1;
            let pair = |i: usize, output: &mut [u8]| {
                let near = u32::from(blend[i]) * 3 + 512;
                output[0] = ((near + u32::from(blend[i.saturating_sub(1)])) >> 10) as u8;
                if let Some(output) = output.get_mut(1) {
                    *output = ((near + u32::from(blend[(i + 1).min(last)])) >> 10) as u8;
                }
            };
            pair(0, &mut self.output[..]);
            let interior = self.output.as_chunks_mut::<2>().0.iter_mut().skip(1);
            for (output, window) in interior.zip(blend.windows(3)) {
                let near = u32::from(window[1]) * 3 + 512;
                output[0] = ((near + u32::from(window[0])) >> 10) as u8;
                output[1] = ((near + u32::from(window[2])) >> 10) as u8;
            }
            if last > 0 {
                pair(last, &mut self.output[last * 2..]);
            }
        } else {
            for (output, tap) in self.output.iter_mut().zip(&self.columns) {
                *output = ((u32::from(self.blend[tap.near]) * (256 - tap.weight)
                    + u32::from(self.blend[tap.far]) * tap.weight
                    + 32768)
                    >> 16) as u8;
            }
        }
        &self.output
    }
}

struct Jpeg {
    width: u32,
    height: u32,
    max_h: usize,
    max_v: usize,
    mcus_w: usize,
    mcus_h: usize,
    progressive: bool,
    components: Vec<Component>,
    quant: [Option<[u16; 64]>; 4],
    dc: [Option<Huffman>; 4],
    ac: [Option<Huffman>; 4],
    restart: usize,
    adobe: Option<u8>,
    jfif: bool,
    orientation: u16,
    icc: Vec<IccChunk>,
    metadata: Vec<Metadata>,
    adobe_rgb: bool,
    /// Whether three components are RGB instead of YCbCr, when the container says so.
    rgb: Option<bool>,
}

// The resolution of a JFIF segment, after its identifier: a version, density unit and the
// horizontal and vertical densities.
fn jfif_resolution(jfif: &[u8]) -> Option<Metadata> {
    let [_, _, unit, x_high, x_low, y_high, y_low, ..] = *jfif else {
        return None;
    };
    let scale = match unit {
        1 => 1.0,
        2 => 2.54,
        _ => return None,
    };
    let [x, y] = [[x_high, x_low], [y_high, y_low]]
        .map(|density| decimal(f64::from(u16::from_be_bytes(density)) * scale, 0));
    let value = if x == y {
        alloc::format!("{x} dpi")
    } else {
        alloc::format!("{x} \u{d7} {y} dpi")
    };
    Some(Metadata::new(
        MetadataGroup::Image,
        "Resolution".into(),
        value,
    ))
}

/// One APP2 part of an ICC profile, which is split to fit in segments.
struct IccChunk {
    sequence: u8,
    count: u8,
    data: Vec<u8>,
}

pub(crate) fn decode(data: &[u8]) -> Result<Image> {
    let mut budget = Budget::default();
    let mut jpeg = Jpeg::new();
    jpeg.read(data, &mut budget)?;
    jpeg.render(&mut budget)
}

/// Decodes a JPEG strip or tile of a TIFF image, after the abbreviated tables stream of its
/// JPEGTables tag, with RGB or YCbCr components as its photometric interpretation says.
#[cfg(feature = "tiff")]
pub(crate) fn decode_tiff(tables: Option<&[u8]>, data: &[u8], rgb: bool) -> Result<Image> {
    let mut budget = Budget::default();
    let mut jpeg = Jpeg::new();
    jpeg.rgb = Some(rgb);
    if let Some(tables) = tables {
        jpeg.read(tables, &mut budget)?;
    }
    jpeg.read(data, &mut budget)?;
    jpeg.render(&mut budget)
}

impl Jpeg {
    const fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            max_h: 0,
            max_v: 0,
            mcus_w: 0,
            mcus_h: 0,
            progressive: false,
            components: Vec::new(),
            quant: [None; 4],
            dc: [None, None, None, None],
            ac: [None, None, None, None],
            restart: 0,
            adobe: None,
            jfif: false,
            orientation: 1,
            icc: Vec::new(),
            metadata: Vec::new(),
            adobe_rgb: false,
            rgb: None,
        }
    }

    // Reads the segments of a stream up to its end, which may only hold tables.
    fn read(&mut self, data: &[u8], budget: &mut Budget) -> Result<()> {
        let mut r = Reader::new(
            data.strip_prefix(&[0xff, 0xd8])
                .ok_or(DecodeError::InvalidMagic)?,
        );
        loop {
            let m = marker(&mut r)?;
            if m == 0xd9 {
                return Ok(());
            }
            if matches!(m, 0xd0..=0xd8 | 0x01) {
                return Err(DecodeError::InvalidData);
            }
            let len = r.be16()?;
            if len < 2 {
                return Err(DecodeError::InvalidData);
            }
            let bytes = r.take(len as usize - 2)?;
            let mut segment = Reader::new(bytes);
            match m {
                0xc0..=0xc2 => self.header(&mut segment, m == 0xc2, budget)?,
                0xc4 => {
                    while segment.remaining() > 0 {
                        let id = segment.byte()?;
                        if id & 15 > 3 || id >> 4 > 1 {
                            return Err(DecodeError::InvalidData);
                        }
                        budget.claim(size_of::<Huffman>() + 256)?;
                        let table = Huffman::read(&mut segment)?;
                        if id >> 4 == 0 {
                            self.dc[(id & 15) as usize] = Some(table);
                        } else {
                            self.ac[(id & 15) as usize] = Some(table);
                        }
                    }
                }
                0xdb => {
                    while segment.remaining() > 0 {
                        let id = segment.byte()?;
                        if id & 15 > 3 || id >> 4 > 1 {
                            return Err(DecodeError::InvalidData);
                        }
                        let mut q = [0; 64];
                        for k in ZIGZAG {
                            q[k] = if id >> 4 == 0 {
                                u16::from(segment.byte()?)
                            } else {
                                segment.be16()?
                            };
                            if q[k] == 0 {
                                return Err(DecodeError::InvalidData);
                            }
                        }
                        self.quant[(id & 15) as usize] = Some(q);
                    }
                }
                0xdd => {
                    self.restart = segment.be16()? as usize;
                    if segment.remaining() != 0 {
                        return Err(DecodeError::InvalidData);
                    }
                }
                0xda => {
                    self.scan(&mut segment, &mut r)?;
                }
                0xe0 => {
                    if let Some(jfif) = bytes.strip_prefix(b"JFIF\0") {
                        self.jfif = true;
                        self.metadata.extend(jfif_resolution(jfif));
                    }
                }
                0xe1 => {
                    if let Some(exif) = Exif::parse(bytes) {
                        self.orientation = exif.orientation.unwrap_or(self.orientation);
                        self.adobe_rgb = exif.adobe_rgb;
                    }
                    if let Some(exif) = bytes.strip_prefix(b"Exif\0\0") {
                        list_exif(exif, &mut self.metadata);
                    } else if let Some(xmp) = bytes.strip_prefix(b"http://ns.adobe.com/xap/1.0/\0")
                    {
                        list_xmp(xmp, &mut self.metadata);
                    }
                }
                0xe2 => {
                    if let Some([sequence, count, data @ ..]) = bytes.strip_prefix(b"ICC_PROFILE\0")
                    {
                        budget.claim(data.len())?;
                        self.icc.push(IccChunk {
                            sequence: *sequence,
                            count: *count,
                            data: data.to_vec(),
                        });
                    }
                }
                0xee => {
                    if bytes.starts_with(b"Adobe") && bytes.len() >= 12 {
                        self.adobe = Some(bytes[11]);
                    }
                }
                0xfe => {
                    let comment = text(bytes);
                    if !comment.is_empty() {
                        self.metadata.push(Metadata::new(
                            MetadataGroup::Text,
                            "Comment".into(),
                            comment,
                        ));
                    }
                }
                0xe3..=0xed | 0xef => {}
                _ => return Err(DecodeError::UnsupportedFeature),
            }
        }
    }
}

fn marker(r: &mut Reader<'_>) -> Result<u8> {
    if r.byte()? != 255 {
        return Err(DecodeError::InvalidData);
    }
    loop {
        let byte = r.byte()?;
        if byte == 0 {
            return Err(DecodeError::InvalidData);
        }
        if byte != 255 {
            return Ok(byte);
        }
    }
}

impl Jpeg {
    fn header(&mut self, r: &mut Reader<'_>, progressive: bool, budget: &mut Budget) -> Result<()> {
        if !self.components.is_empty() {
            return Err(DecodeError::InvalidData);
        }
        if r.byte()? != 8 {
            return Err(DecodeError::UnsupportedFeature);
        }
        self.height = u32::from(r.be16()?);
        self.width = u32::from(r.be16()?);
        pixel_len(self.width, self.height)?;
        self.progressive = progressive;
        let count = r.byte()? as usize;
        if !matches!(count, 1 | 3 | 4) {
            return Err(DecodeError::UnsupportedFeature);
        }
        for _ in 0..count {
            let id = r.byte()?;
            let sample = r.byte()?;
            let h = (sample >> 4) as usize;
            let v = (sample & 15) as usize;
            let q = r.byte()? as usize;
            if !(1..=4).contains(&h)
                || !(1..=4).contains(&v)
                || q > 3
                || self.components.iter().any(|c| c.id == id)
            {
                return Err(DecodeError::InvalidHeader);
            }
            self.max_h = self.max_h.max(h);
            self.max_v = self.max_v.max(v);
            self.components.push(Component {
                id,
                h,
                v,
                quant_id: q,
                blocks_w: 0,
                blocks_h: 0,
                actual_w: 0,
                actual_h: 0,
                coefficients: Vec::new(),
                quant: None,
                approximation: [-1; 64],
            });
        }
        if r.remaining() != 0 {
            return Err(DecodeError::InvalidHeader);
        }
        self.mcus_w = (self.width as usize).div_ceil(self.max_h * 8);
        self.mcus_h = (self.height as usize).div_ceil(self.max_v * 8);
        for c in &mut self.components {
            c.blocks_w = self.mcus_w * c.h;
            c.blocks_h = self.mcus_h * c.v;
            c.actual_w = (self.width as usize * c.h).div_ceil(self.max_h * 8);
            c.actual_h = (self.height as usize * c.v).div_ceil(self.max_v * 8);
            c.coefficients = budget.zeroed(c.blocks_w * c.blocks_h * 64)?;
        }
        Ok(())
    }

    fn scan(&mut self, s: &mut Reader<'_>, r: &mut Reader<'_>) -> Result<()> {
        // Sequential scans fill coefficients once; progressive scans transmit and refine them
        // over multiple passes.
        let count = s.byte()? as usize;
        if count == 0 || count > self.components.len() {
            return Err(DecodeError::InvalidData);
        }
        let mut selectors = [(0usize, 0usize, 0usize); 4];
        let mut blocks = 0;
        for n in 0..count {
            let id = s.byte()?;
            let index = self
                .components
                .iter()
                .position(|c| c.id == id)
                .ok_or(DecodeError::InvalidData)?;
            if selectors[..n].iter().any(|sel| sel.0 == index) {
                return Err(DecodeError::InvalidData);
            }
            let tables = s.byte()?;
            if tables >> 4 > 3 || tables & 15 > 3 {
                return Err(DecodeError::InvalidData);
            }
            let component = &self.components[index];
            blocks += component.h * component.v;
            selectors[n] = (index, (tables >> 4) as usize, (tables & 15) as usize);
        }
        // A non-interleaved scan always has one block per MCU.
        if count > 1 && blocks > 10 {
            return Err(DecodeError::InvalidHeader);
        }
        let start = s.byte()? as usize;
        let end = s.byte()? as usize;
        let approx = s.byte()?;
        let high = approx >> 4;
        let low = approx & 15;
        if s.remaining() != 0 || start > end || end > 63 || high > 13 || low > 13 {
            return Err(DecodeError::InvalidData);
        }
        if self.progressive {
            if (start == 0 && end != 0)
                || (start != 0 && count != 1)
                || (high != 0 && high != low + 1)
            {
                return Err(DecodeError::InvalidData);
            }
        } else if start != 0 || end != 63 || approx != 0 {
            return Err(DecodeError::InvalidData);
        }
        for &(index, dc, ac) in &selectors[..count] {
            let c = &mut self.components[index];
            for a in &mut c.approximation[start..=end] {
                if (high == 0 && *a != -1) || (high != 0 && *a != high as i8) {
                    return Err(DecodeError::InvalidData);
                }
                *a = low as i8;
            }
            if c.quant.is_none() {
                c.quant = Some(self.quant[c.quant_id].ok_or(DecodeError::InvalidData)?);
            }
            if (start == 0 && high == 0 && self.dc[dc].is_none())
                || (end != 0 && self.ac[ac].is_none())
            {
                return Err(DecodeError::InvalidData);
            }
        }
        let first = &self.components[selectors[0].0];
        let (cols, rows) = if count == 1 {
            (first.actual_w, first.actual_h)
        } else {
            (self.mcus_w, self.mcus_h)
        };
        let mut bits = Bits::new(r);
        let mut predictors = [0i32; 4];
        let mut eob = 0u32;
        let mut restart_index = 0;
        for mcu in 0..cols * rows {
            if mcu != 0 && self.restart != 0 && mcu % self.restart == 0 {
                if eob != 0 {
                    return Err(DecodeError::InvalidData);
                }
                bits.align()?;
                if marker(bits.r)? != 0xd0 + restart_index {
                    return Err(DecodeError::InvalidData);
                }
                restart_index = (restart_index + 1) & 7;
                predictors.fill(0);
            }
            for &(index, dc, ac) in &selectors[..count] {
                let c = &mut self.components[index];
                let (bh, bv) = if count == 1 { (1, 1) } else { (c.h, c.v) };
                for y in 0..bv {
                    for x in 0..bh {
                        let block_x = (mcu % cols) * bh + x;
                        let block_y = (mcu / cols) * bv + y;
                        let offset = (block_y * c.blocks_w + block_x) * 64;
                        let block = &mut c.coefficients[offset..offset + 64];
                        if !self.progressive {
                            let size = self.dc[dc]
                                .as_ref()
                                .expect("DC table checked")
                                .symbol(&mut bits)?;
                            if size > 11 {
                                return Err(DecodeError::InvalidData);
                            }
                            predictors[index] = predictors[index]
                                .checked_add(bits.signed(size)?)
                                .filter(|v| v.abs() <= 65535)
                                .ok_or(DecodeError::InvalidData)?;
                            block[0] = predictors[index];
                            ac_first(
                                block,
                                &mut bits,
                                self.ac[ac].as_ref().expect("AC table checked"),
                                1,
                                63,
                                0,
                                &mut eob,
                                false,
                            )?;
                        } else if start == 0 {
                            if high == 0 {
                                let size = self.dc[dc]
                                    .as_ref()
                                    .expect("DC table checked")
                                    .symbol(&mut bits)?;
                                if size > 11 {
                                    return Err(DecodeError::InvalidData);
                                }
                                predictors[index] = predictors[index]
                                    .checked_add(bits.signed(size)?)
                                    .filter(|v| v.abs() <= 65535)
                                    .ok_or(DecodeError::InvalidData)?;
                                block[0] = predictors[index] << low;
                            } else {
                                block[0] |= (bits.get(1)? as i32) << low;
                            }
                        } else if high == 0 {
                            ac_first(
                                block,
                                &mut bits,
                                self.ac[ac].as_ref().expect("AC table checked"),
                                start,
                                end,
                                low,
                                &mut eob,
                                true,
                            )?;
                        } else {
                            ac_refine(
                                block,
                                &mut bits,
                                self.ac[ac].as_ref().expect("AC table checked"),
                                start,
                                end,
                                low,
                                &mut eob,
                            )?;
                        }
                    }
                }
            }
        }
        if eob != 0 {
            return Err(DecodeError::InvalidData);
        }
        bits.align()?;
        Ok(())
    }

    // Joins the APP2 chunks of a complete ICC profile in sequence order.
    fn icc_profile(&mut self) -> Option<Vec<u8>> {
        let count = self.icc.first()?.count;
        self.icc.sort_unstable_by_key(|chunk| chunk.sequence);
        let complete = self.icc.len() == usize::from(count)
            && self
                .icc
                .iter()
                .zip(1..)
                .all(|(chunk, sequence)| chunk.count == count && chunk.sequence == sequence);
        if !complete {
            return None;
        }
        let mut profile = Vec::new();
        for chunk in &self.icc {
            profile.extend_from_slice(&chunk.data);
        }
        Some(profile)
    }

    fn render(mut self, budget: &mut Budget) -> Result<Image> {
        if self.components.is_empty()
            || self
                .components
                .iter()
                .any(|component| component.approximation[0] < 0)
        {
            return Err(DecodeError::InvalidData);
        }
        // Transform component blocks, upsample chroma, convert to RGB, then apply EXIF orientation.
        let mut planes = budget.zeroed::<Vec<u8>>(self.components.len())?;
        for (c, output) in self.components.iter_mut().zip(&mut planes) {
            let stride = c.blocks_w * 8;
            let mut plane = budget.zeroed::<u8>(stride * c.blocks_h * 8)?;
            let table = idct_table(&c.quant.ok_or(DecodeError::InvalidData)?);
            let coefficients = mem::take(&mut c.coefficients);
            let rows = coefficients.as_chunks::<64>().0.chunks_exact(c.blocks_w);
            for (by, blocks) in rows.enumerate() {
                for (bx, block) in blocks.iter().enumerate() {
                    idct(
                        block,
                        &table,
                        &mut plane[by * 8 * stride + bx * 8..],
                        stride,
                    );
                }
            }
            drop(coefficients);
            *output = plane;
        }
        let mut pixels = budget.zeroed(pixel_len(self.width, self.height)?)?;
        let rgb = self.rgb.unwrap_or_else(|| {
            !self.jfif
                && (self.adobe == Some(0)
                    || self
                        .components
                        .iter()
                        .map(|c| c.id)
                        .eq(b"RGB".iter().copied()))
        });
        if self.adobe.is_some_and(|v| v > 2) {
            return Err(DecodeError::UnsupportedFeature);
        }
        let model = match self.components.len() {
            1 => ColorModel::Gray,
            3 => ColorModel::Rgb,
            _ => ColorModel::Cmyk,
        };
        // An embedded profile takes precedence over the EXIF color space.
        let icc = self.icc_profile();
        if let Some(icc) = &icc {
            list_icc(icc, &mut self.metadata);
        }
        let encoding = if self.progressive {
            "Progressive"
        } else {
            "Baseline"
        };
        self.metadata.push(Metadata::new(
            MetadataGroup::Image,
            "Encoding".into(),
            encoding.into(),
        ));
        let transform = match icc {
            Some(icc) => Transform::icc(&icc, model),
            None if self.adobe_rgb && model == ColorModel::Rgb => {
                Transform::rgb(&ADOBE_RGB, [&Curve::gamma(563.0 / 256.0); 3])
            }
            None => None,
        };
        let width = self.width as usize;
        let mut upsamplers = Vec::with_capacity(self.components.len());
        for c in &self.components {
            upsamplers.push(if c.h == self.max_h && c.v == self.max_v {
                None
            } else {
                Some(Upsampler::new(
                    c,
                    width,
                    self.height as usize,
                    (self.max_h, self.max_v),
                    budget,
                )?)
            });
        }
        for (y, row) in pixels.chunks_exact_mut(width * 4).enumerate() {
            let mut rows: [&[u8]; 4] = [&[]; 4];
            for (i, (c, upsampler)) in self.components.iter().zip(&mut upsamplers).enumerate() {
                let stride = c.blocks_w * 8;
                rows[i] = match upsampler {
                    Some(upsampler) => upsampler.row(&planes[i], stride, y),
                    None => &planes[i][y * stride..][..width],
                };
            }
            let row = row.as_chunks_mut::<4>().0;
            match self.components.len() {
                1 => {
                    for (p, &l) in row.iter_mut().zip(rows[0]) {
                        *p = [l, l, l, 255];
                    }
                }
                3 => {
                    let samples = rows[0].iter().zip(rows[1]).zip(rows[2]);
                    if rgb {
                        for (p, ((&a, &b), &c)) in row.iter_mut().zip(samples) {
                            *p = [a, b, c, 255];
                        }
                    } else {
                        for (p, ((&y, &cb), &cr)) in row.iter_mut().zip(samples) {
                            let [r, g, b] = ycbcr(y, cb, cr);
                            *p = [r, g, b, 255];
                        }
                    }
                }
                4 => {
                    for (x, p) in row.iter_mut().enumerate() {
                        let values = [rows[0][x], rows[1][x], rows[2][x], rows[3][x]];
                        let stored = if self.adobe == Some(2) {
                            let [c, m, y] = ycbcr(values[0], values[1], values[2]).map(|v| 255 - v);
                            [c, m, y, values[3]]
                        } else {
                            values
                        };
                        // Adobe files store inverted ink amounts.
                        let ink = if self.adobe.is_some() {
                            stored.map(|v| 255 - v)
                        } else {
                            stored
                        };
                        let [r, g, b] = match &transform {
                            Some(transform) => transform.cmyk(ink),
                            None => array::from_fn(|k| {
                                ((u16::from(255 - ink[k]) * u16::from(255 - ink[3]) + 127) / 255)
                                    as u8
                            }),
                        };
                        *p = [r, g, b, 255];
                    }
                }
                _ => unreachable!("component count checked"),
            }
        }
        if let Some(transform) = transform
            && model != ColorModel::Cmyk
        {
            transform.apply(&mut pixels);
        }
        let (width, height, pixels) =
            orient(self.width, self.height, pixels, self.orientation, budget)?;
        Ok(Image {
            metadata: self.metadata,
            ..Image::still(Format::Jpeg, width, height, pixels)
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn ac_first(
    block: &mut [i32],
    bits: &mut Bits<'_, '_>,
    table: &Huffman,
    start: usize,
    end: usize,
    low: u8,
    eob: &mut u32,
    progressive: bool,
) -> Result<()> {
    if *eob > 0 {
        *eob -= 1;
        return Ok(());
    }
    let mut k = start;
    while k <= end {
        let value = table.symbol(bits)?;
        let run = (value >> 4) as usize;
        let size = value & 15;
        if size == 0 {
            if run == 15 {
                k += 16;
                if k > end + 1 {
                    return Err(DecodeError::InvalidData);
                }
            } else {
                if !progressive && run != 0 {
                    return Err(DecodeError::InvalidData);
                }
                *eob = (1 << run) + bits.get(run as u8)? - 1;
                break;
            }
        } else {
            k += run;
            if k > end || size > 10 {
                return Err(DecodeError::InvalidData);
            }
            block[ZIGZAG[k]] = bits.signed(size)? << low;
            k += 1;
        }
    }
    Ok(())
}

fn refine(value: &mut i32, bits: &mut Bits<'_, '_>, bit: i32) -> Result<()> {
    if bits.get(1)? != 0 && *value & bit == 0 {
        *value += if *value > 0 { bit } else { -bit };
    }
    Ok(())
}

fn ac_refine(
    block: &mut [i32],
    bits: &mut Bits<'_, '_>,
    table: &Huffman,
    start: usize,
    end: usize,
    low: u8,
    eob: &mut u32,
) -> Result<()> {
    let bit = 1 << low;
    let mut k = start;
    if *eob == 0 {
        while k <= end {
            let symbol = table.symbol(bits)?;
            let mut run = (symbol >> 4) as usize;
            let size = symbol & 15;
            let new = if size == 1 {
                if bits.get(1)? != 0 { bit } else { -bit }
            } else if size == 0 {
                if run < 15 {
                    *eob = (1 << run) + bits.get(run as u8)?;
                    break;
                }
                run = 16;
                0
            } else {
                return Err(DecodeError::InvalidData);
            };
            while k <= end {
                let value = &mut block[ZIGZAG[k]];
                if *value != 0 {
                    refine(value, bits, bit)?;
                } else {
                    if run == 0 {
                        break;
                    }
                    run -= 1;
                    if run == 0 && new == 0 {
                        k += 1;
                        break;
                    }
                }
                k += 1;
            }
            if run != 0 {
                return Err(DecodeError::InvalidData);
            }
            if new != 0 {
                if k > end {
                    return Err(DecodeError::InvalidData);
                }
                block[ZIGZAG[k]] = new;
                k += 1;
            }
        }
    }
    if *eob > 0 {
        for &index in &ZIGZAG[k..=end] {
            if block[index] != 0 {
                refine(&mut block[index], bits, bit)?;
            }
        }
        *eob -= 1;
    }
    Ok(())
}

fn ycbcr(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let y = i32::from(y) * 65536;
    let cb = i32::from(cb) - 128;
    let cr = i32::from(cr) - 128;
    [
        (y + 91881 * cr + 32768) >> 16,
        (y - 22554 * cb - 46802 * cr + 32768) >> 16,
        (y + 116130 * cb + 32768) >> 16,
    ]
    .map(|v| v.clamp(0, 255) as u8)
}

/// The EXIF tags that affect decoding.
struct Exif {
    orientation: Option<u16>,
    /// DCF marks Adobe RGB with an uncalibrated color space and the R03 interoperability index.
    adobe_rgb: bool,
}

impl Exif {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let data = bytes.strip_prefix(b"Exif\0\0")?;
        let exif = ExifData::new(data)?;
        let directory = exif.first_directory()?;
        let orientation = exif.orientation();
        let adobe_rgb = (|| {
            let exif_directory = exif.get(directory, EXIF_DIRECTORY)? as usize;
            if exif.get(exif_directory, COLOR_SPACE)? != 0xffff {
                return None;
            }
            let interoperability = exif.get(exif_directory, INTEROPERABILITY_DIRECTORY)? as usize;
            data.get(exif.entry(interoperability, 1, ASCII)?..)?
                .get(..3)
                .filter(|index| *index == b"R03")
        })()
        .is_some();
        Some(Self {
            orientation,
            adobe_rgb,
        })
    }
}

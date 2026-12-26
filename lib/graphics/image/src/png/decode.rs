/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::time::Duration;
use core::{array, mem};

use super::{chunk, paeth};
use crate::color::{self, ColorModel, Curve, Transform};
use crate::metadata::{ExifData, decimal, list_exif, list_icc, list_xmp, orient};
use crate::{
    Area, Budget, DecodeError, Format, Frame, Image, LoopCount, MAX_BYTES, Metadata, MetadataGroup,
    Reader, Result, pixel_len,
};

struct Header {
    width: u32,
    height: u32,
    depth: u8,
    color: ColorType,
    channels: usize,
    interlace: InterlaceMethod,
}

#[derive(Clone, Copy)]
struct Control {
    area: Area,
    delay: Duration,
    dispose: DisposeOp,
    blend: BlendOp,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ColorType {
    Grayscale,
    Truecolor,
    Indexed,
    GrayscaleAlpha,
    TruecolorAlpha,
}

impl Header {
    // The bit depth, color type and interlacing.
    fn metadata(&self) -> Vec<Metadata> {
        let color = match self.color {
            ColorType::Grayscale => "Grayscale",
            ColorType::Truecolor => "RGB",
            ColorType::Indexed => "Palette",
            ColorType::GrayscaleAlpha => "Grayscale with Alpha",
            ColorType::TruecolorAlpha => "RGB with Alpha",
        };
        let mut metadata = vec![
            Metadata::new(
                MetadataGroup::Image,
                "Bit Depth".into(),
                format!("{}", self.depth),
            ),
            Metadata::new(MetadataGroup::Image, "Color Type".into(), color.into()),
        ];
        if self.interlace == InterlaceMethod::Adam7 {
            metadata.push(Metadata::new(
                MetadataGroup::Image,
                "Interlaced".into(),
                "Adam7".into(),
            ));
        }
        metadata
    }
}

impl ColorType {
    const fn channels(self) -> usize {
        match self {
            Self::Grayscale | Self::Indexed => 1,
            Self::GrayscaleAlpha => 2,
            Self::Truecolor => 3,
            Self::TruecolorAlpha => 4,
        }
    }

    const fn accepts_depth(self, depth: u8) -> bool {
        match self {
            Self::Grayscale => matches!(depth, 1 | 2 | 4 | 8 | 16),
            Self::Indexed => matches!(depth, 1 | 2 | 4 | 8),
            _ => matches!(depth, 8 | 16),
        }
    }
}

impl TryFrom<u8> for ColorType {
    type Error = DecodeError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Grayscale),
            2 => Ok(Self::Truecolor),
            3 => Ok(Self::Indexed),
            4 => Ok(Self::GrayscaleAlpha),
            6 => Ok(Self::TruecolorAlpha),
            _ => Err(DecodeError::InvalidHeader),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum InterlaceMethod {
    None,
    Adam7,
}

impl TryFrom<u8> for InterlaceMethod {
    type Error = DecodeError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Adam7),
            _ => Err(DecodeError::InvalidHeader),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum DisposeOp {
    None,
    Background,
    Previous,
}

impl TryFrom<u8> for DisposeOp {
    type Error = DecodeError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Background),
            2 => Ok(Self::Previous),
            _ => Err(DecodeError::InvalidData),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum BlendOp {
    Source,
    Over,
}

impl TryFrom<u8> for BlendOp {
    type Error = DecodeError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Source),
            1 => Ok(Self::Over),
            _ => Err(DecodeError::InvalidData),
        }
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum DataPhase {
    #[default]
    Before,
    In,
    After,
}

impl DataPhase {
    const fn has_idat(self) -> bool {
        !matches!(self, Self::Before)
    }

    fn observe(&mut self, kind: &[u8]) {
        if *self == Self::In && kind != b"IDAT" {
            *self = Self::After;
        }
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum FrameData {
    #[default]
    None,
    Idat,
    Fdat {
        seen: bool,
    },
}

struct PngState {
    palette: [[u8; 4]; 256],
    palette_len: usize,
    transparency: Option<[u16; 3]>,
    seen_transparency: bool,
    animation: Option<(u32, u32)>,
    sequence: u32,
    control: Option<Control>,
    compressed: Vec<u8>,
    canvas: Vec<u8>,
    frames: Vec<Frame>,
    data_phase: DataPhase,
    frame_data: FrameData,
    metadata: Vec<Metadata>,
    color: ColorChunks,
    transform: Option<Transform>,
}

/// The color description chunks, which must come before the image data.
struct ColorChunks {
    cicp: Option<[u8; 2]>,
    icc: Option<Vec<u8>>,
    srgb: bool,
    gamma: Option<u32>,
    chromaticities: Option<color::Primaries>,
}

impl ColorChunks {
    // Uses the first usable description in the PNG priority order: cICP, iCCP, sRGB, then
    // cHRM and gAMA.
    fn transform(&self, model: ColorModel) -> Option<Transform> {
        if let Some((primaries, curve)) = self.cicp.and_then(|[p, t]| color::cicp(p, t)) {
            return Transform::rgb(&primaries, [&curve; 3]);
        }
        if let Some(icc) = &self.icc {
            return Transform::icc(icc, model);
        }
        if self.srgb || (self.gamma.is_none() && self.chromaticities.is_none()) {
            return None;
        }
        // Encoders often write gAMA 1/2.2 for sRGB content.
        let curve = match self.gamma {
            Some(gamma) if !(45000..=46000).contains(&gamma) => {
                Curve::gamma(100_000.0 / f64::from(gamma))
            }
            _ => Curve::SRGB,
        };
        Transform::rgb(&self.chromaticities.unwrap_or(color::SRGB), [&curve; 3])
    }
}

impl PngState {
    const fn new() -> Self {
        Self {
            palette: [[0, 0, 0, 255]; 256],
            palette_len: 0,
            transparency: None,
            seen_transparency: false,
            animation: None,
            sequence: 0,
            control: None,
            compressed: Vec::new(),
            canvas: Vec::new(),
            frames: Vec::new(),
            data_phase: DataPhase::Before,
            frame_data: FrameData::None,
            metadata: Vec::new(),
            color: ColorChunks {
                cicp: None,
                icc: None,
                srgb: false,
                gamma: None,
                chromaticities: None,
            },
            transform: None,
        }
    }

    fn check_sequence(&mut self, value: u32) -> Result<()> {
        if value != self.sequence {
            return Err(DecodeError::InvalidData);
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(DecodeError::InvalidData)?;
        Ok(())
    }

    fn finish_frame(&mut self, header: &Header, budget: &mut Budget, last: bool) -> Result<()> {
        // Validate an excluded default image even though it is not emitted as a frame.
        let Some(control) = self.control else {
            header.raster(header.width, header.height, self, budget)?;
            return Ok(());
        };
        let pixels = header.raster(
            control.area.width as u32,
            control.area.height as u32,
            self,
            budget,
        )?;
        let previous = if !last && control.dispose == DisposeOp::Previous {
            Some(
                control
                    .area
                    .snapshot(&self.canvas, header.width as usize, budget)?,
            )
        } else {
            None
        };
        for (row, source) in pixels.chunks_exact(control.area.width * 4).enumerate() {
            let start = ((control.area.y + row) * header.width as usize + control.area.x) * 4;
            let dest = &mut self.canvas[start..start + source.len()];
            if control.blend == BlendOp::Source {
                dest.copy_from_slice(source);
            } else {
                for (dest, source) in dest
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(source.as_chunks::<4>().0)
                {
                    over(dest, source);
                }
            }
        }
        let pixels = if last {
            mem::take(&mut self.canvas)
        } else {
            budget.copy(&self.canvas)?
        };
        budget.frame(
            &mut self.frames,
            header.width,
            header.height,
            pixels,
            control.delay,
        )?;
        if last {
            return Ok(());
        }
        match control.dispose {
            DisposeOp::Background => {
                control
                    .area
                    .clear(&mut self.canvas, header.width as usize, [0; 4]);
            }
            DisposeOp::Previous => {
                control.area.restore(
                    &mut self.canvas,
                    header.width as usize,
                    &previous.expect("previous canvas was saved"),
                );
            }
            DisposeOp::None => {}
        }
        Ok(())
    }
}

pub(crate) fn decode(data: &[u8]) -> Result<Image> {
    // Parse the chunk stream while retaining the state needed to turn each APNG frame data
    // stream into a fully composited canvas frame.
    let mut r = Reader::new(&data[8..]);
    let (kind, bytes) = chunk(&mut r)?;
    if kind != b"IHDR" || bytes.len() != 13 {
        return Err(DecodeError::InvalidHeader);
    }
    let mut h = Reader::new(bytes);
    let width = h.be32()?;
    let height = h.be32()?;
    let depth = h.byte()?;
    let color = ColorType::try_from(h.byte()?)?;
    if !color.accepts_depth(depth) || h.byte()? != 0 || h.byte()? != 0 {
        return Err(DecodeError::InvalidHeader);
    }
    let interlace = InterlaceMethod::try_from(h.byte()?)?;
    let len = pixel_len(width, height)?;
    let header = Header {
        width,
        height,
        depth,
        color,
        channels: color.channels(),
        interlace,
    };
    let mut budget = Budget::default();
    let mut state = PngState::new();
    let mut orientation = 1;
    state.metadata = header.metadata();
    loop {
        let (kind, bytes) = chunk(&mut r)?;
        state.data_phase.observe(kind);
        match kind {
            b"PLTE" => {
                if state.data_phase.has_idat()
                    || state.palette_len != 0
                    || state.seen_transparency
                    || matches!(color, ColorType::Grayscale | ColorType::GrayscaleAlpha)
                    || bytes.is_empty()
                    || bytes.len() % 3 != 0
                    || bytes.len() > 768
                {
                    return Err(DecodeError::InvalidData);
                }
                state.palette_len = bytes.len() / 3;
                if color == ColorType::Indexed && state.palette_len > 1 << depth {
                    return Err(DecodeError::InvalidData);
                }
                for (entry, rgb) in state
                    .palette
                    .iter_mut()
                    .zip(bytes.as_chunks::<3>().0.iter())
                {
                    entry[..3].copy_from_slice(rgb);
                }
            }
            b"tRNS" => {
                if state.data_phase.has_idat() || state.seen_transparency {
                    return Err(DecodeError::InvalidData);
                }
                state.seen_transparency = true;
                let mut t = Reader::new(bytes);
                match color {
                    ColorType::Grayscale if bytes.len() == 2 => {
                        let value = t.be16()?;
                        if depth < 16 && value >= 1 << depth {
                            return Err(DecodeError::InvalidData);
                        }
                        state.transparency = Some([value, value, value]);
                    }
                    ColorType::Truecolor if bytes.len() == 6 => {
                        let values = [t.be16()?, t.be16()?, t.be16()?];
                        if depth < 16 && values.iter().any(|v| *v > 255) {
                            return Err(DecodeError::InvalidData);
                        }
                        state.transparency = Some(values);
                    }
                    ColorType::Indexed
                        if state.palette_len != 0
                            && !bytes.is_empty()
                            && bytes.len() <= state.palette_len =>
                    {
                        for (entry, alpha) in state.palette.iter_mut().zip(bytes) {
                            entry[3] = *alpha;
                        }
                    }
                    _ => return Err(DecodeError::InvalidData),
                }
            }
            b"acTL" => {
                if state.data_phase.has_idat() || state.animation.is_some() || bytes.len() != 8 {
                    return Err(DecodeError::InvalidData);
                }
                let mut a = Reader::new(bytes);
                let count = a.be32()?;
                let plays = a.be32()?;
                if count == 0 {
                    return Err(DecodeError::InvalidData);
                }
                state.animation = Some((count, plays));
                state.canvas = budget.zeroed(len)?;
            }
            b"fcTL" => {
                if state.animation.is_none() || bytes.len() != 26 {
                    return Err(DecodeError::InvalidData);
                }
                if state.data_phase.has_idat() {
                    state.finish_frame(&header, &mut budget, false)?;
                    state.compressed.clear();
                } else if state.control.is_some() {
                    return Err(DecodeError::InvalidData);
                }
                let mut c = Reader::new(bytes);
                state.check_sequence(c.be32()?)?;
                let w = c.be32()? as usize;
                let h = c.be32()? as usize;
                let x = c.be32()? as usize;
                let y = c.be32()? as usize;
                let area = Area {
                    x,
                    y,
                    width: w,
                    height: h,
                }
                .validate(width, height)?;
                if !state.data_phase.has_idat()
                    && (x != 0 || y != 0 || w != width as usize || h != height as usize)
                {
                    return Err(DecodeError::InvalidData);
                }
                let num = c.be16()?;
                let den = c.be16()?;
                let delay = Duration::from_nanos(
                    u64::from(num) * 1_000_000_000 / u64::from(if den == 0 { 100 } else { den }),
                );
                let dispose = DisposeOp::try_from(c.byte()?)?;
                let blend = BlendOp::try_from(c.byte()?)?;
                state.frame_data = if state.data_phase.has_idat() {
                    FrameData::Fdat { seen: false }
                } else {
                    FrameData::Idat
                };
                state.control = Some(Control {
                    area,
                    delay,
                    dispose,
                    blend,
                });
            }
            b"IDAT" => {
                if state.data_phase == DataPhase::After
                    || (color == ColorType::Indexed && state.palette_len == 0)
                {
                    return Err(DecodeError::InvalidData);
                }
                if state.data_phase == DataPhase::Before {
                    let model = if matches!(color, ColorType::Grayscale | ColorType::GrayscaleAlpha)
                    {
                        ColorModel::Gray
                    } else {
                        ColorModel::Rgb
                    };
                    state.transform = state.color.transform(model);
                }
                state.data_phase = DataPhase::In;
                budget.append(&mut state.compressed, bytes)?;
            }
            b"fdAT" => {
                if !state.data_phase.has_idat()
                    || !matches!(state.frame_data, FrameData::Fdat { .. })
                    || state.control.is_none()
                    || state.animation.is_none()
                    || bytes.len() < 4
                {
                    return Err(DecodeError::InvalidData);
                }
                let mut f = Reader::new(bytes);
                state.check_sequence(f.be32()?)?;
                budget.append(&mut state.compressed, f.take(f.remaining())?)?;
                state.frame_data = FrameData::Fdat { seen: true };
            }
            b"IEND" => {
                if !bytes.is_empty() || !state.data_phase.has_idat() || r.remaining() != 0 {
                    return Err(DecodeError::InvalidData);
                }
                if state.animation.is_none() {
                    let pixels = header.raster(width, height, &state, &mut budget)?;
                    let (width, height, pixels) =
                        orient(width, height, pixels, orientation, &mut budget)?;
                    return Ok(Image {
                        metadata: state.metadata,
                        ..Image::still(Format::Png, width, height, pixels)
                    });
                }
                // A non-default animation frame must have an fdAT stream.
                if state.frame_data == (FrameData::Fdat { seen: false }) {
                    return Err(DecodeError::InvalidData);
                }
                state.finish_frame(&header, &mut budget, true)?;
                let (count, plays) = state.animation.expect("animation was checked");
                if state.frames.len() != count as usize {
                    return Err(DecodeError::InvalidData);
                }
                // EXIF can follow image data. Rotate only the fully composited frames.
                if orientation != 1 {
                    for frame in &mut state.frames {
                        let bitmap = &mut frame.bitmap;
                        (bitmap.width, bitmap.height, bitmap.data) = orient(
                            width,
                            height,
                            mem::take(&mut bitmap.data),
                            orientation,
                            &mut budget,
                        )?;
                    }
                }
                return Ok(Image {
                    format: Format::Png,
                    frames: state.frames,
                    largest_frame: 0,
                    is_animated: true,
                    loop_count: if plays == 0 {
                        LoopCount::Infinite
                    } else {
                        LoopCount::Finite(plays)
                    },
                    metadata: state.metadata,
                });
            }
            // Color chunks after the image data are ignored, as are malformed ones.
            b"cICP" if !state.data_phase.has_idat() => {
                if let [primaries, transfer, 0, 1] = *bytes {
                    state.color.cicp = Some([primaries, transfer]);
                }
            }
            b"iCCP" if !state.data_phase.has_idat() => {
                if let Some((_name, [0, data @ ..])) = split_nul(bytes) {
                    state.color.icc = deflate::zlib_decompress(data, MAX_BYTES - budget.used)
                        .ok()
                        .filter(|icc| budget.claim(icc.len()).is_ok());
                    if let Some(icc) = &state.color.icc {
                        list_icc(icc, &mut state.metadata);
                    }
                }
            }
            b"sRGB" if !state.data_phase.has_idat() => {
                state.color.srgb = true;
                let intent = match bytes {
                    [0] => "Perceptual",
                    [1] => "Relative Colorimetric",
                    [2] => "Saturation",
                    [3] => "Absolute Colorimetric",
                    _ => "Unknown",
                };
                state.metadata.push(Metadata::new(
                    MetadataGroup::Image,
                    "Rendering Intent".into(),
                    intent.into(),
                ));
            }
            b"gAMA" if !state.data_phase.has_idat() => {
                if let Ok(&value) = <&[u8; 4]>::try_from(bytes) {
                    state.color.gamma = Some(u32::from_be_bytes(value)).filter(|v| *v != 0);
                    if let Some(gamma) = state.color.gamma {
                        state.metadata.push(Metadata::new(
                            MetadataGroup::Image,
                            "Gamma".into(),
                            decimal(100_000.0 / f64::from(gamma), 2),
                        ));
                    }
                }
            }
            b"pHYs" => {
                if let [x @ .., 1] = bytes
                    && let Ok(x) = <[u8; 8]>::try_from(x)
                {
                    let [x, y] = [0, 4].map(|at| {
                        let value = u32::from_be_bytes(x[at..at + 4].try_into().expect("four"));
                        decimal(f64::from(value) * 0.0254, 0)
                    });
                    let value = if x == y {
                        format!("{x} dpi")
                    } else {
                        format!("{x} \u{d7} {y} dpi")
                    };
                    state.metadata.push(Metadata::new(
                        MetadataGroup::Image,
                        "Resolution".into(),
                        value,
                    ));
                }
            }
            b"tIME" => {
                if let &[year_high, year_low, month, day, hour, minute, second] = bytes {
                    let year = u16::from_be_bytes([year_high, year_low]);
                    state.metadata.push(Metadata::new(
                        MetadataGroup::Image,
                        "Date Modified".into(),
                        format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"),
                    ));
                }
            }
            b"eXIf" => {
                if let Some(value) = ExifData::new(bytes).and_then(|exif| exif.orientation()) {
                    orientation = value;
                }
                list_exif(bytes, &mut state.metadata);
            }
            b"cHRM" if !state.data_phase.has_idat() => {
                if let Ok(values) = <&[u8; 32]>::try_from(bytes) {
                    let [white, red, green, blue] = array::from_fn(|i| {
                        array::from_fn(|j| {
                            let at = (i * 2 + j) * 4;
                            let value = u32::from_be_bytes(
                                values[at..at + 4].try_into().expect("four bytes"),
                            );
                            f64::from(value) / 100_000.0
                        })
                    });
                    state.color.chromaticities = Some([white, red, green, blue]);
                }
            }
            // Malformed text is ancillary and skipped.
            b"tEXt" | b"zTXt" | b"iTXt" => {
                if let Some((keyword, text)) = text_entry(kind, bytes, &mut budget) {
                    if keyword == "XML:com.adobe.xmp" {
                        list_xmp(text.as_bytes(), &mut state.metadata);
                    } else {
                        state
                            .metadata
                            .push(Metadata::new(MetadataGroup::Text, keyword, text));
                    }
                }
            }
            _ if kind[0] & 32 == 0 => return Err(DecodeError::UnsupportedFeature),
            _ => {}
        }
    }
}

// Reads the keyword and text of a tEXt, zTXt or iTXt chunk.
fn text_entry(kind: &[u8], bytes: &[u8], budget: &mut Budget) -> Option<(String, String)> {
    let mut inflate = |data: &[u8]| {
        let data = deflate::zlib_decompress(data, MAX_BYTES - budget.used).ok()?;
        budget.claim(data.len()).ok()?;
        Some(data)
    };
    let (keyword, rest) = split_nul(bytes)?;
    let text = match (kind, rest) {
        (b"tEXt", text) => latin1(text),
        (b"zTXt", [0, data @ ..]) => latin1(&inflate(data)?),
        (b"iTXt", [compressed @ (0 | 1), 0, rest @ ..]) => {
            let (_language, rest) = split_nul(rest)?;
            let (_translated_keyword, data) = split_nul(rest)?;
            let data = if *compressed == 1 {
                inflate(data)?
            } else {
                data.to_vec()
            };
            String::from_utf8(data).ok()?
        }
        _ => return None,
    };
    Some((latin1(keyword), text))
}

fn split_nul(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|byte| *byte == 0)?;
    Some((&bytes[..end], &bytes[end + 1..]))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

// SIMD has no integer division, but an f64 division of these integers below 2^53 is exact
// enough: a true quotient that is not whole lies at least 1/alpha from the next integer.
// A zero alpha zeroes every numerator, so the divisor of one clears the pixel.
fn over(d: &mut [u8; 4], s: &[u8; 4]) {
    let sa = u32::from(s[3]);
    let da = u32::from(d[3]) * (255 - sa);
    let alpha = sa * 255 + da;
    let divisor = f64::from(alpha.max(1));
    let channel = |k: usize| {
        (f64::from(u32::from(s[k]) * sa * 255 + u32::from(d[k]) * da + alpha / 2) / divisor) as u8
    };
    *d = [
        channel(0),
        channel(1),
        channel(2),
        ((alpha + 127) / 255) as u8,
    ];
}

const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

impl Header {
    fn raster(
        &self,
        width: u32,
        height: u32,
        state: &PngState,
        budget: &mut Budget,
    ) -> Result<Vec<u8>> {
        let palette = &state.palette[..state.palette_len];
        let transform = state.transform.as_ref();
        // Adam7 writes seven sparse passes into one output; ordinary PNG uses one full-size pass.
        let passes = if self.interlace == InterlaceMethod::Adam7 {
            &ADAM7[..]
        } else {
            &[(0, 0, 1, 1)][..]
        };
        let width = width as usize;
        let height = height as usize;
        let mut expected = 0usize;
        for &(x, y, dx, dy) in passes {
            let w = width.saturating_sub(x).div_ceil(dx);
            let rows = height.saturating_sub(y).div_ceil(dy);
            if w > 0 && rows > 0 {
                expected = expected
                    .checked_add(
                        png_row_bytes(w, self.channels, self.depth)?
                            .checked_add(1)
                            .ok_or(DecodeError::ImageTooLarge)?
                            .checked_mul(rows)
                            .ok_or(DecodeError::ImageTooLarge)?,
                    )
                    .ok_or(DecodeError::ImageTooLarge)?;
            }
        }
        budget.claim(expected)?;
        // Chunk CRCs already cover the compressed stream, so the Adler-32 trailer must be
        // present but is not verified. Decompression allocates fallibly and never beyond the
        // expected size.
        let mut raw =
            deflate::zlib_decompress_unchecked(&state.compressed, expected).map_err(|error| {
                match error {
                    deflate::Error::OutOfMemory => DecodeError::ImageTooLarge,
                    _ => DecodeError::InvalidData,
                }
            })?;
        if raw.len() != expected {
            return Err(DecodeError::InvalidData);
        }
        let mut pixels = budget.zeroed(pixel_len(width as u32, height as u32)?)?;
        // Palettes convert once per entry and 16-bit samples before their reduction to 8 bits;
        // other samples convert after expansion.
        let mut converted = [[0; 4]; 256];
        let palette = match transform {
            Some(transform) if self.color == ColorType::Indexed => {
                converted[..palette.len()].copy_from_slice(palette);
                transform.apply(converted.as_flattened_mut());
                &converted[..palette.len()]
            }
            _ => palette,
        };
        let wide = transform.filter(|_| self.depth == 16);
        let bpp = (self.channels * self.depth as usize).div_ceil(8);
        // Interlaced passes expand into a contiguous row first, so expansion always vectorizes.
        let mut scratch = if passes.len() > 1 {
            budget.zeroed::<[u8; 4]>(width)?
        } else {
            Vec::new()
        };
        let mut cursor = 0;
        for &(x, y, dx, dy) in passes {
            let w = width.saturating_sub(x).div_ceil(dx);
            let rows = height.saturating_sub(y).div_ceil(dy);
            if w == 0 || rows == 0 {
                continue;
            }
            let bytes = png_row_bytes(w, self.channels, self.depth)?;
            let mut previous = None;
            for row in 0..rows {
                let filter = raw[cursor];
                cursor += 1;
                let scan_start = cursor;
                let scan = if let Some(previous_start) = previous {
                    let (before, current) = raw.split_at_mut(scan_start);
                    let previous = &before[previous_start..previous_start + bytes];
                    let scan = &mut current[..bytes];
                    unfilter(scan, Some(previous), bpp, filter)?;
                    scan
                } else {
                    let scan = &mut raw[scan_start..scan_start + bytes];
                    unfilter(scan, None, bpp, filter)?;
                    scan
                };
                let dest = &mut pixels.as_chunks_mut::<4>().0[(y + row * dy) * width + x..];
                if dx == 1 {
                    self.expand(scan, &mut dest[..w], palette, state.transparency, wide)?;
                } else {
                    let expanded = &mut scratch[..w];
                    self.expand(scan, expanded, palette, state.transparency, wide)?;
                    for (pixel, expanded) in dest.iter_mut().step_by(dx).zip(expanded) {
                        *pixel = *expanded;
                    }
                }
                previous = Some(scan_start);
                cursor += bytes;
            }
        }
        if let Some(transform) = transform
            && self.depth != 16
            && self.color != ColorType::Indexed
        {
            transform.apply(&mut pixels);
        }
        Ok(pixels)
    }
}

impl Header {
    // Converts one unfiltered scanline to RGBA8, choosing the sample layout once per row.
    fn expand(
        &self,
        scan: &[u8],
        dest: &mut [[u8; 4]],
        palette: &[[u8; 4]],
        transparency: Option<[u16; 3]>,
        transform: Option<&Transform>,
    ) -> Result<()> {
        let alpha = |key: bool| if key { 0 } else { 255 };
        let color16 = |samples: [u16; 3]| {
            transform.map_or_else(|| samples.map(scale_16_to_8), |t| t.rgb16(samples))
        };
        match (self.color, self.depth) {
            (ColorType::TruecolorAlpha, 8) => {
                dest.copy_from_slice(&scan.as_chunks::<4>().0[..dest.len()])
            }
            (ColorType::TruecolorAlpha, _) => {
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<8>().0) {
                    let [r, g, b] = color16(array::from_fn(|i| sample16(s, i)));
                    *p = [r, g, b, scale_16_to_8(sample16(s, 3))];
                }
            }
            (ColorType::Truecolor, 8) => {
                let key = transparency.map(|t| t.map(|v| v as u8));
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<3>().0) {
                    *p = [s[0], s[1], s[2], alpha(key == Some(*s))];
                }
            }
            (ColorType::Truecolor, _) => {
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<6>().0) {
                    let samples = array::from_fn(|i| sample16(s, i));
                    let [r, g, b] = color16(samples);
                    *p = [r, g, b, alpha(transparency == Some(samples))];
                }
            }
            (ColorType::GrayscaleAlpha, 8) => {
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<2>().0) {
                    *p = [s[0], s[0], s[0], s[1]];
                }
            }
            (ColorType::GrayscaleAlpha, _) => {
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<4>().0) {
                    let [r, g, b] = color16([sample16(s, 0); 3]);
                    *p = [r, g, b, scale_16_to_8(sample16(s, 1))];
                }
            }
            (ColorType::Grayscale, 16) => {
                for (p, s) in dest.iter_mut().zip(scan.as_chunks::<2>().0) {
                    let sample = sample16(s, 0);
                    let [r, g, b] = color16([sample; 3]);
                    *p = [r, g, b, alpha(transparency.is_some_and(|t| t[0] == sample))];
                }
            }
            (ColorType::Grayscale, 8) => {
                let key = transparency.map(|t| t[0]);
                for (p, &s) in dest.iter_mut().zip(scan) {
                    *p = [s, s, s, alpha(key == Some(u16::from(s)))];
                }
            }
            (ColorType::Indexed, 8) => {
                // One vectorized range check per row, then plain lookups.
                if usize::from(scan.iter().copied().max().unwrap_or(0)) >= palette.len() {
                    return Err(DecodeError::InvalidData);
                }
                for (p, &s) in dest.iter_mut().zip(scan) {
                    *p = palette[usize::from(s)];
                }
            }
            (ColorType::Grayscale | ColorType::Indexed, depth) => {
                let depth = depth as usize;
                let mask = ((1u16 << depth) - 1) as u8;
                for (col, p) in dest.iter_mut().enumerate() {
                    let bit = col * depth;
                    let sample = (scan[bit / 8] >> (8 - depth - bit % 8)) & mask;
                    *p = if self.color == ColorType::Indexed {
                        *palette
                            .get(sample as usize)
                            .ok_or(DecodeError::InvalidData)?
                    } else {
                        let value = (u16::from(sample) * 255 / u16::from(mask)) as u8;
                        let key = transparency.is_some_and(|t| t[0] == u16::from(sample));
                        [value, value, value, alpha(key)]
                    };
                }
            }
        }
        Ok(())
    }
}

fn png_row_bytes(width: usize, channels: usize, depth: u8) -> Result<usize> {
    width
        .checked_mul(channels)
        .and_then(|samples| samples.checked_mul(depth as usize))
        .and_then(|bits| bits.checked_add(7))
        .map(|bits| bits / 8)
        .ok_or(DecodeError::ImageTooLarge)
}

// Reads the big-endian 16-bit sample at `index`.
const fn sample16(bytes: &[u8], index: usize) -> u16 {
    u16::from_be_bytes([bytes[index * 2], bytes[index * 2 + 1]])
}

pub(super) const fn scale_16_to_8(value: u16) -> u8 {
    ((value as u32 + 128) / 257) as u8
}

fn unfilter(row: &mut [u8], previous: Option<&[u8]>, bpp: usize, filter: u8) -> Result<()> {
    if filter > 4 || previous.is_some_and(|previous| row.len() != previous.len()) {
        return Err(DecodeError::InvalidData);
    }
    if let (2, Some(previous)) = (filter, previous) {
        add_bytes(row, previous);
        return Ok(());
    }
    // Rows of 8- and 16-bit samples hold whole pixels; packed samples use one-byte pixels.
    match bpp {
        1 => unfilter_pixels::<1>(row, previous, filter),
        2 => unfilter_pixels::<2>(row, previous, filter),
        3 => unfilter_pixels::<3>(row, previous, filter),
        4 => unfilter_pixels::<4>(row, previous, filter),
        6 => unfilter_pixels::<6>(row, previous, filter),
        8 => unfilter_pixels::<8>(row, previous, filter),
        _ => unreachable!("PNG pixels are 1, 2, 3, 4, 6 or 8 bytes"),
    }
    Ok(())
}

// Carries the left pixel `a` and upper-left pixel `c` in registers across the row.
fn unfilter_pixels<const N: usize>(row: &mut [u8], previous: Option<&[u8]>, filter: u8) {
    let row = row.as_chunks_mut::<N>().0;
    let mut a = [0u8; N];
    match (filter, previous) {
        (1 | 4, None) | (1, Some(_)) => {
            for x in row {
                for k in 0..N {
                    x[k] = x[k].wrapping_add(a[k]);
                }
                a = *x;
            }
        }
        (3, None) => {
            for x in row {
                for k in 0..N {
                    x[k] = x[k].wrapping_add(a[k] / 2);
                }
                a = *x;
            }
        }
        (3, Some(previous)) => {
            for (x, b) in row.iter_mut().zip(previous.as_chunks::<N>().0) {
                for k in 0..N {
                    x[k] = x[k].wrapping_add(a[k].midpoint(b[k]));
                }
                a = *x;
            }
        }
        (4, Some(previous)) => {
            let mut c = [0u8; N];
            for (x, b) in row.iter_mut().zip(previous.as_chunks::<N>().0) {
                // The channels are independent, so predicting them apart can use SIMD.
                let mut predicted = [0; N];
                for k in 0..N {
                    predicted[k] = paeth(a[k], b[k], c[k]);
                }
                for k in 0..N {
                    x[k] = x[k].wrapping_add(predicted[k]);
                }
                a = *x;
                c = *b;
            }
        }
        _ => {}
    }
}

fn add_bytes(dest: &mut [u8], source: &[u8]) {
    let (dest_chunks, dest_tail) = dest.as_chunks_mut::<16>();
    let (source_chunks, source_tail) = source.as_chunks::<16>();
    for (dest, source) in dest_chunks.iter_mut().zip(source_chunks) {
        for (dest, source) in dest.iter_mut().zip(source) {
            *dest = dest.wrapping_add(*source);
        }
    }
    for (dest, source) in dest_tail.iter_mut().zip(source_tail) {
        *dest = dest.wrapping_add(*source);
    }
}

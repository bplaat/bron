/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::time::Duration;
use core::{array, iter, mem};

use crc::{CRC_32_ISO_HDLC, Crc};
use deflate::Level;

use super::color::{self, ColorModel, Curve, Transform};
use super::metadata::{ExifData, decimal, list_exif, list_icc, list_xmp, orient};
use super::{
    Area, Bitmap, Budget, Compression, DecodeError, EncodeError, Format, Frame, Image, LoopCount,
    MAX_BYTES, Metadata, MetadataGroup, Reader, Result, pixel_len,
};

// MARK: Decoder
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
enum ColorType {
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
enum InterlaceMethod {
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
enum DisposeOp {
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
enum BlendOp {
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

pub(super) fn decode(data: &[u8]) -> Result<Image> {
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

fn chunk<'a>(r: &mut Reader<'a>) -> Result<(&'a [u8], &'a [u8])> {
    let len = r.be32()? as usize;
    if len > 0x7fff_ffff {
        return Err(DecodeError::InvalidData);
    }
    let kind = r.take(4)?;
    if !kind.iter().all(u8::is_ascii_alphabetic) || kind[2] & 32 != 0 {
        return Err(DecodeError::InvalidData);
    }
    let bytes = r.take(len)?;
    let expected = r.be32()?;
    if chunk_crc(kind, bytes) != expected {
        return Err(DecodeError::InvalidData);
    }
    Ok((kind, bytes))
}

static CRC32: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);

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

fn chunk_crc(kind: &[u8], data: &[u8]) -> u32 {
    let mut digest = CRC32.digest();
    digest.update(kind);
    digest.update(data);
    digest.finalize()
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

const fn scale_16_to_8(value: u16) -> u8 {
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

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a16, b16, c16) = (i16::from(a), i16::from(b), i16::from(c));
    let pa = (b16 - c16).abs();
    let pb = (a16 - c16).abs();
    let pc = (a16 + b16 - 2 * c16).abs();
    // Selects rather than branches; ties prefer a, then b, as the specification requires.
    let (predictor, best) = if pb < pa { (b, pb) } else { (a, pa) };
    if pc < best { c } else { predictor }
}

// MARK: Encoder
fn write_chunk(
    out: &mut Vec<u8>,
    kind: &[u8; 4],
    data: &[u8],
) -> core::result::Result<(), EncodeError> {
    let len = u32::try_from(data.len()).map_err(|_| EncodeError::ImageTooLarge)?;
    out.try_reserve(
        data.len()
            .checked_add(12)
            .ok_or(EncodeError::ImageTooLarge)?,
    )
    .map_err(|_| EncodeError::ImageTooLarge)?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&chunk_crc(kind, data).to_be_bytes());
    Ok(())
}

#[derive(Clone, Copy)]
enum PngColor {
    Gray(u8),
    Rgb,
    GrayAlpha,
    Rgba,
    Indexed(u8),
}

impl PngColor {
    const fn channels(self) -> usize {
        match self {
            Self::Gray(_) | Self::Indexed(_) => 1,
            Self::Rgb => 3,
            Self::GrayAlpha => 2,
            Self::Rgba => 4,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Gray(_) => 0,
            Self::Rgb => 2,
            Self::GrayAlpha => 4,
            Self::Rgba => 6,
            Self::Indexed(_) => 3,
        }
    }

    const fn depth(self) -> u8 {
        match self {
            Self::Gray(depth) | Self::Indexed(depth) => depth,
            _ => 8,
        }
    }
}

fn png_palette_lookup(palette: &[[u8; 4]]) -> [u64; 512] {
    let mut lookup = [0u64; 512];
    for (index, pixel) in palette.iter().enumerate() {
        let key = u32::from_be_bytes(*pixel);
        lookup[super::encoder::palette_slot(&lookup, key)] =
            (u64::from(key) << 9) | (index as u64 + 1);
    }
    lookup
}

fn png_palette<'a>(bitmaps: impl Iterator<Item = &'a Bitmap>) -> Option<Vec<[u8; 4]>> {
    let mut palette = Vec::with_capacity(256);
    let mut lookup = [0u64; 512];
    for bitmap in bitmaps {
        for pixel in bitmap.data.as_chunks::<4>().0 {
            let key = u32::from_be_bytes(*pixel);
            let slot = super::encoder::palette_slot(&lookup, key);
            if lookup[slot] == 0 {
                if palette.len() == 256 {
                    return None;
                }
                palette.push(*pixel);
                lookup[slot] = u64::from(key) << 9 | 1;
            }
        }
    }
    // Translucent entries first keep the tRNS chunk as short as possible.
    palette.sort_by_key(|pixel| pixel[3] == 255);
    Some(palette)
}

fn png_transparent_key<'a>(bitmaps: impl Iterator<Item = &'a Bitmap> + Clone) -> Option<[u8; 3]> {
    let mut key = None;
    for bitmap in bitmaps.clone() {
        for pixel in bitmap.data.as_chunks::<4>().0 {
            match pixel[3] {
                0 if key.is_none_or(|color| color == pixel[..3]) => {
                    key = Some([pixel[0], pixel[1], pixel[2]]);
                }
                255 => {}
                _ => return None,
            }
        }
    }
    let key = key?;
    for bitmap in bitmaps {
        if bitmap
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 255 && pixel[..3] == key)
        {
            return None;
        }
    }
    Some(key)
}

fn png_color<'a>(bitmaps: impl Iterator<Item = &'a Bitmap>, ignore_alpha: bool) -> PngColor {
    let mut color = false;
    let mut alpha = false;
    let mut gray_depth = 1;
    for bitmap in bitmaps {
        for p in bitmap.data.as_chunks::<4>().0 {
            color |= p[0] != p[1] || p[1] != p[2];
            alpha |= !ignore_alpha && p[3] != 255;
            gray_depth = gray_depth.max(if p[0] == 0 || p[0] == 255 {
                1
            } else if p[0] % 85 == 0 {
                2
            } else if p[0] % 17 == 0 {
                4
            } else {
                8
            });
            if color && alpha {
                return PngColor::Rgba;
            }
        }
    }
    match (color, alpha) {
        (false, false) => PngColor::Gray(gray_depth),
        (true, false) => PngColor::Rgb,
        (false, true) => PngColor::GrayAlpha,
        (true, true) => PngColor::Rgba,
    }
}

fn png_filter(row: &[u8], previous: &[u8], bpp: usize, filter: u8, output: &mut Vec<u8>) {
    output.clear();
    output.push(filter);
    let (head, tail) = row.split_at(bpp);
    let (up_head, up_tail) = previous.split_at(bpp);
    // Splitting off the first pixel removes the missing-left-neighbor branch from each loop.
    match filter {
        0 => output.extend_from_slice(row),
        1 => {
            output.extend_from_slice(head);
            output.extend(
                tail.iter()
                    .zip(row)
                    .map(|(&value, &left)| value.wrapping_sub(left)),
            );
        }
        2 => output.extend(
            row.iter()
                .zip(previous)
                .map(|(&value, &up)| value.wrapping_sub(up)),
        ),
        3 => {
            output.extend(
                head.iter()
                    .zip(up_head)
                    .map(|(&value, &up)| value.wrapping_sub(up / 2)),
            );
            output.extend(
                tail.iter()
                    .zip(up_tail)
                    .zip(row)
                    .map(|((&value, &up), &left)| value.wrapping_sub(left.midpoint(up))),
            );
        }
        _ => {
            output.extend(
                head.iter()
                    .zip(up_head)
                    .map(|(&value, &up)| value.wrapping_sub(up)),
            );
            output.extend(tail.iter().zip(up_tail).zip(row.iter().zip(previous)).map(
                |((&value, &up), (&left, &upper_left))| {
                    value.wrapping_sub(paeth(left, up, upper_left))
                },
            ));
        }
    }
}

// The summed distances from zero of filtered bytes, which estimates how well they compress.
fn png_filter_cost(filtered: impl Iterator<Item = u8>) -> u32 {
    filtered
        .map(|value| u32::from(value.min(value.wrapping_neg())))
        .sum()
}

fn png_best_filter(row: &[u8], previous: &[u8], bpp: usize) -> u8 {
    // Bytes cost at most 128, so the 32-bit sums of a block can't overflow.
    const BLOCK: usize = 1 << 16;
    let mut scores = [0u64; 5];
    for (&value, &up) in row[..bpp].iter().zip(previous) {
        let predictors = [0, 0, up, up / 2, up];
        for (score, predictor) in scores.iter_mut().zip(predictors) {
            *score += u64::from(png_filter_cost([value.wrapping_sub(predictor)].into_iter()));
        }
    }
    // A loop per filter, with its own sum, lets every filter vectorize on its own.
    for (((values, ups), lefts), upper_lefts) in row[bpp..]
        .chunks(BLOCK)
        .zip(previous[bpp..].chunks(BLOCK))
        .zip(row.chunks(BLOCK))
        .zip(previous.chunks(BLOCK))
    {
        let block = [
            png_filter_cost(values.iter().copied()),
            png_filter_cost(
                values
                    .iter()
                    .zip(lefts)
                    .map(|(&value, &left)| value.wrapping_sub(left)),
            ),
            png_filter_cost(
                values
                    .iter()
                    .zip(ups)
                    .map(|(&value, &up)| value.wrapping_sub(up)),
            ),
            png_filter_cost(
                values
                    .iter()
                    .zip(ups)
                    .zip(lefts)
                    .map(|((&value, &up), &left)| value.wrapping_sub(left.midpoint(up))),
            ),
            png_filter_cost(
                values
                    .iter()
                    .zip(ups)
                    .zip(lefts.iter().zip(upper_lefts))
                    .map(|((&value, &up), (&left, &upper_left))| {
                        value.wrapping_sub(paeth(left, up, upper_left))
                    }),
            ),
        ];
        for (score, block) in scores.iter_mut().zip(block) {
            *score += u64::from(block);
        }
    }
    scores
        .iter()
        .enumerate()
        .min_by_key(|&(_, score)| score)
        .expect("PNG has filters")
        .0 as u8
}

fn png_brute_filter(
    row: &[u8],
    previous: &[u8],
    bpp: usize,
    output: &[u8],
    scratch: &mut Vec<u8>,
    trial: &mut Vec<u8>,
) -> u8 {
    // Deflating each candidate after a window of earlier output lets matches against
    // previous rows count, which per-row byte statistics cannot see.
    const WINDOW: usize = 16 * 1024;
    let context = &output[output.len().saturating_sub(WINDOW)..];
    (0..5)
        .min_by_key(|&filter| {
            png_filter(row, previous, bpp, filter, scratch);
            trial.clear();
            trial.extend_from_slice(context);
            trial.extend_from_slice(scratch);
            deflate::compress(trial, Level::Fast).len()
        })
        .expect("PNG has filters")
}

fn png_filtered(
    raw: &[u8],
    row_len: usize,
    bpp: usize,
    mut choose: impl FnMut(&[u8], &[u8], &[u8]) -> u8,
) -> core::result::Result<Vec<u8>, EncodeError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(raw.len())
        .map_err(|_| EncodeError::ImageTooLarge)?;
    let zero = vec![0; row_len];
    let mut previous: &[u8] = &zero;
    let mut filtered_row = Vec::with_capacity(row_len + 1);
    for scanline in raw.chunks_exact(row_len + 1) {
        let row = &scanline[1..];
        let filter = choose(row, previous, &output);
        png_filter(row, previous, bpp, filter, &mut filtered_row);
        output.extend_from_slice(&filtered_row);
        previous = row;
    }
    Ok(output)
}

fn png_palette_index(pixel: &[u8; 4], lookup: &[u64; 512]) -> u8 {
    (lookup[super::encoder::palette_slot(lookup, u32::from_be_bytes(*pixel))] - 1) as u8
}

fn png_row(source: &[u8], color: PngColor, palette_lookup: Option<&[u64; 512]>, row: &mut [u8]) {
    let pixels = source.as_chunks::<4>().0;
    if let PngColor::Gray(depth) | PngColor::Indexed(depth) = color
        && depth < 8
    {
        for (x, pixel) in pixels.iter().enumerate() {
            let index = match color {
                PngColor::Gray(_) => pixel[0] / (255 / ((1 << depth) - 1)),
                PngColor::Indexed(_) => {
                    png_palette_index(pixel, palette_lookup.expect("indexed PNG has palette"))
                }
                _ => unreachable!(),
            };
            let bit = x * usize::from(depth);
            row[bit / 8] |= index << (8 - usize::from(depth) - bit % 8);
        }
        return;
    }
    match color {
        PngColor::Gray(_) => {
            for (dest, pixel) in row.iter_mut().zip(pixels) {
                *dest = pixel[0];
            }
        }
        PngColor::Rgb => {
            for (dest, &[r, g, b, _]) in row.as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
                *dest = [r, g, b];
            }
        }
        PngColor::GrayAlpha => {
            for (dest, &[gray, _, _, alpha]) in row.as_chunks_mut::<2>().0.iter_mut().zip(pixels) {
                *dest = [gray, alpha];
            }
        }
        PngColor::Rgba => row.copy_from_slice(source),
        PngColor::Indexed(_) => {
            let lookup = palette_lookup.expect("indexed PNG has palette");
            for (dest, pixel) in row.iter_mut().zip(pixels) {
                *dest = png_palette_index(pixel, lookup);
            }
        }
    }
}

fn compressed_frame(
    bitmap: &Bitmap,
    color: PngColor,
    palette_lookup: Option<&[u64; 512]>,
    compression: Compression,
) -> core::result::Result<Vec<u8>, EncodeError> {
    let source_stride = bitmap.width as usize * 4;
    let row_len = if let PngColor::Gray(depth) | PngColor::Indexed(depth) = color
        && depth < 8
    {
        (bitmap.width as usize * usize::from(depth)).div_ceil(8)
    } else {
        bitmap.width as usize * color.channels()
    };
    let len = row_len
        .checked_add(1)
        .and_then(|n| n.checked_mul(bitmap.height as usize))
        .ok_or(EncodeError::ImageTooLarge)?;
    let mut raw = Vec::new();
    raw.try_reserve_exact(len)
        .map_err(|_| EncodeError::ImageTooLarge)?;
    raw.resize(len, 0);
    for (row, source) in raw
        .chunks_exact_mut(row_len + 1)
        .zip(bitmap.data.chunks_exact(source_stride))
    {
        // Leave the filter byte and any unused bits of packed pixels at zero.
        png_row(source, color, palette_lookup, &mut row[1..]);
    }
    if compression == Compression::None {
        return Ok(deflate::zlib_compress(&raw, Level::Store));
    }
    let bpp = if color.depth() < 8 {
        1
    } else {
        color.channels()
    };
    let mut best: Option<Vec<u8>> = None;
    // Candidates compete at the default level; max compression crunches only the final
    // winner in `encode`.
    let mut consider = |data: &[u8]| {
        let candidate = deflate::zlib_compress(data, Level::Default);
        if best
            .as_ref()
            .is_none_or(|best| candidate.len() < best.len())
        {
            best = Some(candidate);
        }
    };
    let msad = |row: &[u8], previous: &[u8], _: &[u8]| png_best_filter(row, previous, bpp);
    if compression == Compression::Normal {
        consider(&raw);
        // Palette and packed samples rarely benefit from prediction. Unfiltered rows
        // also often win on screenshots, whose repeated content deflate matches directly.
        if color.depth() == 8 && !matches!(color, PngColor::Indexed(_)) {
            consider(&png_filtered(&raw, row_len, bpp, msad)?);
        }
        return Ok(best.expect("PNG has a candidate"));
    }
    consider(&raw);
    consider(&png_filtered(&raw, row_len, bpp, msad)?);
    let mut scratch = Vec::with_capacity(row_len + 1);
    let mut trial = Vec::new();
    let brute = png_filtered(&raw, row_len, bpp, |row, previous, output| {
        png_brute_filter(row, previous, bpp, output, &mut scratch, &mut trial)
    })?;
    consider(&brute);
    Ok(best.expect("PNG has a candidate"))
}

const fn png_palette_depth(len: usize) -> u8 {
    match len {
        0..=2 => 1,
        3..=4 => 2,
        5..=16 => 4,
        _ => 8,
    }
}

pub(super) fn encode(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[Frame])>,
    compression: Compression,
    text: &[(&str, &str)],
) -> core::result::Result<Vec<u8>, EncodeError> {
    let chunks = text_chunks(text)?;
    let png = encode_smallest(bitmap, animation, compression)?;
    let png = if compression == Compression::Max {
        crunch_streams(&png)?
    } else {
        png
    };
    // The text follows the signature and IHDR, so readers find it before the image data.
    Ok([&png[..33], &chunks, &png[33..]].concat())
}

// Writes Latin-1 text as tEXt and other text as UTF-8 iTXt chunks.
fn text_chunks(text: &[(&str, &str)]) -> core::result::Result<Vec<u8>, EncodeError> {
    let latin1 =
        |text: &str| -> Option<Vec<u8>> { text.chars().map(|c| u8::try_from(c).ok()).collect() };
    let mut out = Vec::new();
    for (keyword, text) in text {
        let keyword = latin1(keyword)
            .filter(|keyword| {
                (1..=79).contains(&keyword.len())
                    && keyword
                        .iter()
                        .all(|byte| matches!(byte, b' '..=b'~' | 0xa1..=0xff))
                    && keyword.first() != Some(&b' ')
                    && keyword.last() != Some(&b' ')
                    && !keyword.windows(2).any(|pair| pair == b"  ")
            })
            .ok_or(EncodeError::InvalidText)?;
        if text.contains('\0') {
            return Err(EncodeError::InvalidText);
        }
        match latin1(text) {
            Some(text) => write_chunk(&mut out, b"tEXt", &[&keyword, &[0][..], &text].concat())?,
            None => write_chunk(
                &mut out,
                b"iTXt",
                &[&keyword, &[0, 0, 0, 0, 0][..], text.as_bytes()].concat(),
            )?,
        }
    }
    Ok(out)
}

// Crunching is slow, so it runs once on the image data streams of the chosen candidate.
fn crunch_streams(png: &[u8]) -> core::result::Result<Vec<u8>, EncodeError> {
    let mut out = png[..8].to_vec();
    let mut r = Reader::new(&png[8..]);
    loop {
        let (kind, data) = chunk(&mut r).expect("encoded chunk");
        let kind = kind.first_chunk().expect("chunk type");
        // An fdAT stream follows its sequence number.
        let prefix = match kind {
            b"IDAT" => Some(0),
            b"fdAT" => Some(4),
            _ => None,
        };
        let crunched = prefix.and_then(|prefix| {
            let raw = deflate::zlib_decompress(&data[prefix..], usize::MAX).ok()?;
            let stream = deflate::zlib_compress(&raw, Level::Crunch);
            (prefix + stream.len() < data.len()).then(|| [&data[..prefix], &stream].concat())
        });
        write_chunk(&mut out, kind, crunched.as_deref().unwrap_or(data))?;
        if kind == b"IEND" {
            return Ok(out);
        }
    }
}

struct EncodeFrame<'a> {
    bitmap: &'a Bitmap,
    delay: Duration,
}

fn encode_smallest(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[Frame])>,
    compression: Compression,
) -> core::result::Result<Vec<u8>, EncodeError> {
    let frames: Vec<_> = animation
        .map(|(_, frames)| frames)
        .unwrap_or_default()
        .iter()
        .map(|frame| EncodeFrame {
            bitmap: &frame.bitmap,
            delay: frame.delay,
        })
        .collect();
    let animation = animation.map(|(loop_count, _)| (loop_count, frames.as_slice()));
    let best = encode_layouts(bitmap, animation, compression)?;
    if compression != Compression::Max {
        return Ok(best);
    }
    let cleared = match animation {
        Some((loop_count, frames)) => {
            let cleared: Vec<_> = frames
                .iter()
                .map(|frame| clear_transparent(frame.bitmap))
                .collect();
            if cleared.iter().all(Option::is_none) {
                return Ok(best);
            }
            let frames: Vec<_> = frames
                .iter()
                .zip(&cleared)
                .map(|(frame, cleared)| EncodeFrame {
                    bitmap: cleared.as_ref().unwrap_or(frame.bitmap),
                    delay: frame.delay,
                })
                .collect();
            encode_layouts(frames[0].bitmap, Some((loop_count, &frames)), compression)?
        }
        None => match clear_transparent(bitmap) {
            Some(cleared) => encode_layouts(&cleared, None, compression)?,
            None => return Ok(best),
        },
    };
    Ok(if cleared.len() < best.len() {
        cleared
    } else {
        best
    })
}

// Fully transparent pixels look the same in any color, and uniform ones compress best.
fn clear_transparent(bitmap: &Bitmap) -> Option<Bitmap> {
    // Batched checks and an unconditional store let both scans vectorize.
    let hidden = |pixel: &[u8; 4]| u8::from(pixel[3] == 0 && *pixel != [0; 4]);
    if bitmap
        .data
        .as_chunks::<4>()
        .0
        .chunks(256)
        .all(|block| block.iter().fold(0, |any, pixel| any | hidden(pixel)) == 0)
    {
        return None;
    }
    let mut data = bitmap.data.clone();
    for pixel in data.as_chunks_mut::<4>().0 {
        *pixel = if pixel[3] == 0 { [0; 4] } else { *pixel };
    }
    Some(Bitmap { data, ..*bitmap })
}

fn encode_layouts(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[EncodeFrame<'_>])>,
    compression: Compression,
) -> core::result::Result<Vec<u8>, EncodeError> {
    let bitmaps: Vec<_> = match animation {
        Some((_, frames)) => frames.iter().map(|frame| frame.bitmap).collect(),
        None => vec![bitmap],
    };
    if compression == Compression::None {
        return encode_png_variant(bitmap, animation, compression, None, None);
    }
    let palette = png_palette(bitmaps.iter().copied());
    let key = png_transparent_key(bitmaps.iter().copied());
    if compression == Compression::Normal {
        // Pick the layout that is usually smallest instead of compressing each one:
        // a palette unless packed grayscale is as small, then a color key over alpha.
        let gray_depth = match png_color(bitmaps.iter().copied(), false) {
            PngColor::Gray(depth) => Some(depth),
            _ => None,
        };
        let palette = palette.filter(|palette| {
            gray_depth.is_none_or(|depth| png_palette_depth(palette.len()) < depth)
        });
        let key = key.filter(|_| palette.is_none());
        return encode_png_variant(bitmap, animation, compression, palette.as_deref(), key);
    }
    let mut best = encode_png_variant(bitmap, animation, compression, None, None)?;
    let candidates = [
        palette.map(|palette| (Some(palette), None)),
        key.map(|key| (None, Some(key))),
    ];
    for (palette, key) in candidates.into_iter().flatten() {
        let candidate =
            encode_png_variant(bitmap, animation, compression, palette.as_deref(), key)?;
        if candidate.len() < best.len() {
            best = candidate;
        }
    }
    Ok(best)
}

fn encode_png_variant(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[EncodeFrame<'_>])>,
    compression: Compression,
    palette: Option<&[[u8; 4]]>,
    transparent_key: Option<[u8; 3]>,
) -> core::result::Result<Vec<u8>, EncodeError> {
    let color = if let Some(palette) = palette {
        PngColor::Indexed(png_palette_depth(palette.len()))
    } else if let Some((_, frames)) = animation {
        png_color(
            frames.iter().map(|frame| frame.bitmap),
            transparent_key.is_some(),
        )
    } else {
        png_color(iter::once(bitmap), transparent_key.is_some())
    };
    // Grayscale is a smaller layout, so no compression keeps 8-bit RGB or RGBA samples
    let color = match color {
        PngColor::Gray(_) | PngColor::Rgb if compression == Compression::None => PngColor::Rgb,
        PngColor::GrayAlpha if compression == Compression::None => PngColor::Rgba,
        color => color,
    };
    let palette_lookup = palette.map(png_palette_lookup);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&bitmap.width.to_be_bytes());
    ihdr.extend_from_slice(&bitmap.height.to_be_bytes());
    ihdr.extend_from_slice(&[color.depth(), color.code(), 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr)?;
    if let Some(key) = transparent_key {
        if matches!(color, PngColor::Gray(_)) {
            let depth = color.depth();
            let value = key[0] / (255 / ((1 << depth) - 1));
            write_chunk(&mut out, b"tRNS", &u16::from(value).to_be_bytes())?;
        } else {
            let samples = [0, key[0], 0, key[1], 0, key[2]];
            write_chunk(&mut out, b"tRNS", &samples)?;
        }
    }
    if let Some(palette) = palette {
        let mut colors = Vec::with_capacity(palette.len() * 3);
        for pixel in palette {
            colors.extend_from_slice(&pixel[..3]);
        }
        write_chunk(&mut out, b"PLTE", &colors)?;
        if let Some(last) = palette.iter().rposition(|pixel| pixel[3] != 255) {
            let alpha: Vec<_> = palette[..=last].iter().map(|pixel| pixel[3]).collect();
            write_chunk(&mut out, b"tRNS", &alpha)?;
        }
    }
    if let Some((loop_count, frames)) = animation {
        let plays = match loop_count {
            LoopCount::Infinite => 0,
            LoopCount::Finite(n) if n != 0 => n,
            _ => return Err(EncodeError::InvalidTiming),
        };
        let count = u32::try_from(frames.len()).map_err(|_| EncodeError::ImageTooLarge)?;
        let mut actl = Vec::with_capacity(8);
        actl.extend_from_slice(&count.to_be_bytes());
        actl.extend_from_slice(&plays.to_be_bytes());
        write_chunk(&mut out, b"acTL", &actl)?;
        let mut sequence = 0u32;
        for (i, frame) in frames.iter().enumerate() {
            let nanos = frame.delay.as_nanos();
            let mut divisor = 1_000_000_000u128;
            let mut remainder = nanos;
            while remainder != 0 {
                (divisor, remainder) = (remainder, divisor % remainder);
            }
            let delay = u16::try_from(nanos / divisor).map_err(|_| EncodeError::InvalidTiming)?;
            let timebase =
                u16::try_from(1_000_000_000 / divisor).map_err(|_| EncodeError::InvalidTiming)?;
            let region = if i != 0 && compression != Compression::None {
                Some(super::encoder::crop_changed(
                    frames[i - 1].bitmap,
                    frame.bitmap,
                )?)
            } else {
                None
            };
            let (mut x, mut y, mut frame_bitmap) = if let Some((x, y, bitmap)) = &region {
                (*x, *y, bitmap)
            } else {
                (0, 0, frame.bitmap)
            };
            let mut compressed =
                compressed_frame(frame_bitmap, color, palette_lookup.as_ref(), compression)?;
            if region.is_some() && compression == Compression::Max {
                let full =
                    compressed_frame(frame.bitmap, color, palette_lookup.as_ref(), compression)?;
                if full.len() < compressed.len() {
                    (x, y, frame_bitmap) = (0, 0, frame.bitmap);
                    compressed = full;
                }
            }
            let mut control = Vec::with_capacity(26);
            control.extend_from_slice(&sequence.to_be_bytes());
            control.extend_from_slice(&frame_bitmap.width.to_be_bytes());
            control.extend_from_slice(&frame_bitmap.height.to_be_bytes());
            control.extend_from_slice(&x.to_be_bytes());
            control.extend_from_slice(&y.to_be_bytes());
            control.extend_from_slice(&delay.to_be_bytes());
            control.extend_from_slice(&timebase.to_be_bytes());
            control.extend_from_slice(&[0, 0]);
            write_chunk(&mut out, b"fcTL", &control)?;
            sequence = sequence.checked_add(1).ok_or(EncodeError::ImageTooLarge)?;
            if i == 0 {
                write_chunk(&mut out, b"IDAT", &compressed)?;
            } else {
                let mut data = Vec::new();
                data.try_reserve_exact(
                    compressed
                        .len()
                        .checked_add(4)
                        .ok_or(EncodeError::ImageTooLarge)?,
                )
                .map_err(|_| EncodeError::ImageTooLarge)?;
                data.extend_from_slice(&sequence.to_be_bytes());
                data.extend_from_slice(&compressed);
                write_chunk(&mut out, b"fdAT", &data)?;
                sequence = sequence.checked_add(1).ok_or(EncodeError::ImageTooLarge)?;
            }
        }
    } else {
        write_chunk(
            &mut out,
            b"IDAT",
            &compressed_frame(bitmap, color, palette_lookup.as_ref(), compression)?,
        )?;
    }
    write_chunk(&mut out, b"IEND", &[])?;
    Ok(out)
}

pub(super) fn encode_animation(
    frames: &[Frame],
    loop_count: LoopCount,
    compression: Compression,
    text: &[(&str, &str)],
) -> core::result::Result<Vec<u8>, EncodeError> {
    encode(
        &frames[0].bitmap,
        Some((loop_count, frames)),
        compression,
        text,
    )
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EncodeOptions, Format, encode, encode_animation, encode_animation_with_options,
        encode_with_options,
    };

    fn smallest() -> EncodeOptions<'static> {
        EncodeOptions {
            compression: Compression::Max,
            ..EncodeOptions::default()
        }
    }

    #[test]
    fn text_round_trips() {
        let bitmap = Bitmap::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128]).unwrap();
        let text = [("Thumb::Image::Width", "600"), ("Title", "Café ☕")];
        for compression in [Compression::Normal, Compression::Max] {
            let options = EncodeOptions {
                compression,
                png_text: &text,
                ..EncodeOptions::default()
            };
            let png = encode_with_options(&bitmap, Format::Png, options).unwrap();
            // Latin-1 text uses tEXt, other text UTF-8 iTXt, both after IHDR.
            assert_eq!(&png[37..41], b"tEXt");
            assert!(png.windows(4).any(|kind| kind == b"iTXt"));
            let decoded = crate::decode(&png).unwrap();
            assert_eq!(decoded.pixels(), bitmap.data());
            assert!(decoded.text().eq(text));
        }
        let frames = [Frame::new(bitmap, Duration::from_millis(100))];
        let options = EncodeOptions {
            png_text: &text[..1],
            ..EncodeOptions::default()
        };
        let apng =
            encode_animation_with_options(Format::Png, &frames, LoopCount::Infinite, options)
                .unwrap();
        assert_eq!(
            crate::decode(&apng).unwrap().text().next(),
            Some(("Thumb::Image::Width", "600"))
        );
    }

    #[test]
    fn decodes_compressed_text() {
        let compressed = deflate::zlib_compress(b"Hello", Level::Default);
        let mut png = encode(&Bitmap::new(1, 1, vec![0; 4]).unwrap(), Format::Png).unwrap();
        let mut chunks = Vec::new();
        write_chunk(&mut chunks, b"zTXt", &[b"A\0\0", &compressed[..]].concat()).unwrap();
        write_chunk(
            &mut chunks,
            b"iTXt",
            &[b"B\0\x01\0nl\0B\0", &compressed[..]].concat(),
        )
        .unwrap();
        // Malformed text is skipped.
        write_chunk(&mut chunks, b"tEXt", b"no separator").unwrap();
        png.splice(33..33, chunks);
        let image = crate::decode(&png).unwrap();
        let text: Vec<_> = image.text().collect();
        assert_eq!(text, [("A", "Hello"), ("B", "Hello")]);
    }

    #[test]
    fn rejects_invalid_text_keywords() {
        let bitmap = Bitmap::new(1, 1, vec![0; 4]).unwrap();
        let long = "k".repeat(80);
        for keyword in ["", " lead", "trail ", "two  spaces", "tab\t", "☕", &long] {
            let options = EncodeOptions {
                png_text: &[(keyword, "text")],
                ..EncodeOptions::default()
            };
            assert_eq!(
                encode_with_options(&bitmap, Format::Png, options),
                Err(EncodeError::InvalidText)
            );
        }
        let options = EncodeOptions {
            png_text: &[("Key", "nul\0")],
            ..EncodeOptions::default()
        };
        assert_eq!(
            encode_with_options(&bitmap, Format::Png, options),
            Err(EncodeError::InvalidText)
        );
    }

    use crate::MAX_BYTES;

    #[test]
    fn indexed_lookup_handles_full_palette() {
        let mut pixels = Vec::new();
        for y in 0..16u8 {
            for x in 0..16u8 {
                pixels.extend_from_slice(&[x * 16, y * 16, x ^ y, 255]);
            }
        }
        let bitmap = Bitmap::new(16, 16, pixels).unwrap();
        let palette = png_palette(iter::once(&bitmap)).unwrap();
        assert_eq!(palette.len(), 256);
        let encoded = encode_png_variant(&bitmap, None, Compression::Max, Some(&palette), None)
            .expect("indexed PNG");
        assert_eq!(crate::decode(&encoded).unwrap().pixels(), bitmap.data());
    }

    #[test]
    fn max_png_uses_transparent_color_without_an_alpha_channel() {
        // Varied colors make an alpha channel cost more than a tRNS chunk.
        let mut pixels = Vec::new();
        for y in 0..64u8 {
            for x in 0..64u8 {
                pixels.extend_from_slice(&[
                    x.wrapping_mul(37) ^ y.wrapping_mul(11),
                    x.wrapping_mul(y),
                    x ^ y,
                    255,
                ]);
            }
        }
        pixels[3] = 0;
        let bitmap = Bitmap::new(64, 64, pixels).unwrap();
        let normal = encode(&bitmap, Format::Png).unwrap();
        let max = encode_with_options(&bitmap, Format::Png, smallest()).unwrap();
        assert!(max.windows(4).any(|bytes| bytes == b"tRNS"));
        assert!(max.len() < normal.len());
        assert_eq!(crate::decode(&max).unwrap().pixels(), bitmap.data());

        let gray = Bitmap::new(2, 1, vec![85, 85, 85, 0, 170, 170, 170, 255]).unwrap();
        let encoded =
            encode_png_variant(&gray, None, Compression::Normal, None, Some([85, 85, 85])).unwrap();
        assert_eq!(encoded[24], 2);
        assert_eq!(crate::decode(&encoded).unwrap().pixels(), gray.data());

        let collision = Bitmap::new(2, 1, vec![85, 85, 85, 0, 85, 85, 85, 255]).unwrap();
        assert_eq!(png_transparent_key(iter::once(&collision)), None);

        let mut second = bitmap.data().to_vec();
        second[4..8].copy_from_slice(&[255, 0, 0, 255]);
        let frames = [
            Frame::new(bitmap, Duration::from_millis(100)),
            Frame::new(
                Bitmap::new(64, 64, second).unwrap(),
                Duration::from_millis(100),
            ),
        ];
        let encoded = encode_png_variant(
            &frames[0].bitmap,
            Some((
                LoopCount::Infinite,
                &frames.each_ref().map(|frame| EncodeFrame {
                    bitmap: &frame.bitmap,
                    delay: frame.delay,
                }),
            )),
            Compression::Max,
            None,
            Some([0, 0, 0]),
        )
        .unwrap();
        let decoded = crate::decode(&encoded).unwrap();
        for (actual, expected) in decoded.frames().iter().zip(&frames) {
            assert_eq!(actual.pixels(), expected.pixels());
        }
    }

    #[test]
    fn format_values_are_validated() {
        assert!(matches!(
            ColorType::try_from(6),
            Ok(ColorType::TruecolorAlpha)
        ));
        assert!(ColorType::try_from(1).is_err());
        assert!(matches!(
            InterlaceMethod::try_from(1),
            Ok(InterlaceMethod::Adam7)
        ));
        assert!(InterlaceMethod::try_from(2).is_err());
        assert!(DisposeOp::try_from(3).is_err());
        assert!(BlendOp::try_from(2).is_err());
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&chunk_crc(kind, data).to_be_bytes());
    }

    fn png_header(width: u32, height: u32, depth: u8, color: u8) -> Vec<u8> {
        png_header_with_interlace(width, height, depth, color, 0)
    }

    fn png_header_with_interlace(
        width: u32,
        height: u32,
        depth: u8,
        color: u8,
        interlace: u8,
    ) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = width.to_be_bytes().to_vec();
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[depth, color, 0, 0, interlace]);
        chunk(&mut out, b"IHDR", &header);
        out
    }

    fn png_finish(mut out: Vec<u8>, scanlines: &[u8]) -> Vec<u8> {
        chunk(
            &mut out,
            b"IDAT",
            &deflate::zlib_compress(scanlines, Level::Default),
        );
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn decodes_16_bit_png_types_to_rgba8() {
        let mut grayscale = png_header(2, 1, 16, 0);
        chunk(&mut grayscale, b"tRNS", &[0xab, 0xcd]);
        assert_eq!(
            decode(&png_finish(grayscale, &[0, 0x12, 0x34, 0xab, 0xcd]))
                .expect("16-bit grayscale")
                .pixels(),
            &[0x12, 0x12, 0x12, 255, 0xab, 0xab, 0xab, 0]
        );

        let mut truecolor = png_header(1, 1, 16, 2);
        chunk(
            &mut truecolor,
            b"tRNS",
            &[0x12, 0x35, 0x56, 0x78, 0x9a, 0xbc],
        );
        assert_eq!(
            decode(&png_finish(
                truecolor,
                &[0, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]
            ))
            .expect("16-bit truecolor")
            .pixels(),
            &[0x12, 0x56, 0x9a, 255]
        );

        assert_eq!(
            decode(&png_finish(
                png_header(1, 1, 16, 4),
                &[0, 0x12, 0x34, 0xab, 0xcd]
            ))
            .expect("16-bit grayscale-alpha")
            .pixels(),
            &[0x12, 0x12, 0x12, 0xab]
        );
        assert_eq!(
            decode(&png_finish(
                png_header_with_interlace(1, 1, 16, 6, 1),
                &[0, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]
            ))
            .expect("16-bit Adam7 RGBA")
            .pixels(),
            &[0x12, 0x56, 0x9a, 0xde]
        );
    }

    #[test]
    fn packed_grayscale_palette_and_transparency() {
        for depth in [1, 2, 4, 8] {
            let max = ((1u16 << depth) - 1) as u8;
            let mut h = png_header(2, 1, depth, 0);
            chunk(&mut h, b"tRNS", &[0, max]);
            let scan = if depth == 8 {
                vec![0, 0, max]
            } else {
                vec![0, max << (8 - 2 * depth)]
            };
            assert_eq!(
                decode(&png_finish(h, &scan)).expect("gray").pixels(),
                &[0, 0, 0, 255, 255, 255, 255, 0]
            );
            let mut h = png_header(2, 1, depth, 3);
            chunk(&mut h, b"PLTE", &[255, 0, 0, 0, 255, 0]);
            chunk(&mut h, b"tRNS", &[255, 50]);
            let scan = if depth == 8 {
                vec![0, 0, 1]
            } else {
                vec![0, 1 << (8 - 2 * depth)]
            };
            assert_eq!(
                decode(&png_finish(h, &scan)).expect("palette").pixels(),
                &[255, 0, 0, 255, 0, 255, 0, 50]
            );
        }
        let mut h = png_header(1, 1, 8, 2);
        chunk(&mut h, b"tRNS", &[0, 10, 0, 20, 0, 30]);
        assert_eq!(
            decode(&png_finish(h, &[0, 10, 20, 30]))
                .expect("RGB transparency")
                .pixels(),
            &[10, 20, 30, 0]
        );
    }

    fn frame_control(out: &mut Vec<u8>, seq: u32, area: [u32; 4], disposal: u8, blend: u8) {
        let mut bytes = seq.to_be_bytes().to_vec();
        for v in area {
            bytes.extend_from_slice(&v.to_be_bytes());
        }
        bytes.extend_from_slice(&[0, 1, 0, 10, disposal, blend]);
        chunk(out, b"fcTL", &bytes);
    }

    #[test]
    fn exif_rotates_still_and_animated_pixels() {
        for animated in [false, true] {
            let mut out = png_header(2, 1, 8, 2);
            if animated {
                chunk(&mut out, b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
                frame_control(&mut out, 0, [2, 1, 0, 0], 0, 0);
            }
            chunk(
                &mut out,
                b"eXIf",
                b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0",
            );
            let image = decode(&png_finish(out, &[0, 1, 2, 3, 4, 5, 6])).unwrap();
            assert_eq!((image.width(), image.height()), (1, 2));
            assert_eq!(image.pixels(), [4, 5, 6, 255, 1, 2, 3, 255]);
        }
    }

    #[test]
    fn single_frame_apng_retains_animation_metadata() {
        let scanline = [0, 255, 0, 0, 255];
        let still = decode(&png_finish(png_header(1, 1, 8, 6), &scanline)).expect("static PNG");
        assert!(!still.is_animated());
        assert_eq!(still.loop_count(), LoopCount::Finite(1));

        let mut animated = png_header(1, 1, 8, 6);
        chunk(&mut animated, b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
        frame_control(&mut animated, 0, [1, 1, 0, 0], 0, 0);
        let image = decode(&png_finish(animated, &scanline)).expect("single-frame APNG");
        assert!(image.is_animated());
        assert_eq!(image.loop_count(), LoopCount::Infinite);
        assert_eq!(image.frames().len(), 1);
        assert_eq!(image.pixels(), still.pixels());
    }

    #[test]
    fn apng_blending_disposal_and_excluded_default() {
        for excluded in [false, true] {
            let mut out = png_header(2, 1, 8, 6);
            chunk(&mut out, b"acTL", &[0, 0, 0, 4, 0, 0, 0, 2]);
            let compressed =
                deflate::zlib_compress(&[0, 255, 0, 0, 255, 255, 0, 0, 255], Level::Default);
            if excluded {
                chunk(&mut out, b"IDAT", &compressed);
            }
            frame_control(&mut out, 0, [2, 1, 0, 0], 0, 0);
            let mut seq = 1u32;
            if excluded {
                let mut bytes = seq.to_be_bytes().to_vec();
                bytes.extend_from_slice(&compressed);
                chunk(&mut out, b"fdAT", &bytes);
                seq += 1;
            } else {
                chunk(&mut out, b"IDAT", &compressed);
            }
            frame_control(&mut out, seq, [1, 1, 0, 0], 2, 1);
            seq += 1;
            let mut bytes = seq.to_be_bytes().to_vec();
            bytes.extend_from_slice(&deflate::zlib_compress(
                &[0, 0, 0, 255, 128],
                Level::Default,
            ));
            chunk(&mut out, b"fdAT", &bytes);
            seq += 1;
            frame_control(&mut out, seq, [1, 1, 1, 0], 1, 0);
            seq += 1;
            let mut bytes = seq.to_be_bytes().to_vec();
            bytes.extend_from_slice(&deflate::zlib_compress(
                &[0, 0, 255, 0, 255],
                Level::Default,
            ));
            chunk(&mut out, b"fdAT", &bytes);
            seq += 1;
            frame_control(&mut out, seq, [1, 1, 0, 0], 0, 1);
            seq += 1;
            let mut bytes = seq.to_be_bytes().to_vec();
            bytes.extend_from_slice(&deflate::zlib_compress(&[0; 5], Level::Default));
            chunk(&mut out, b"fdAT", &bytes);
            chunk(&mut out, b"IEND", &[]);
            let image = decode(&out).expect("APNG");
            assert!(image.is_animated());
            assert_eq!(image.loop_count(), LoopCount::Finite(2));
            assert_eq!(image.frames().len(), 4);
            assert_eq!(image.frames()[3].pixels(), &[255, 0, 0, 255, 0, 0, 0, 0]);
            assert_eq!(
                image.frames()[1].pixels(),
                &[127, 0, 128, 255, 255, 0, 0, 255]
            );
            assert_eq!(
                image.frames()[2].pixels(),
                &[255, 0, 0, 255, 0, 255, 0, 255]
            );
            assert!(
                image
                    .frames()
                    .iter()
                    .all(|f| f.delay() == Duration::from_millis(100))
            );
        }
    }

    #[test]
    fn allocation_limits_and_bad_png_streams() {
        assert_eq!(
            pixel_len(u32::MAX, u32::MAX),
            Err(DecodeError::ImageTooLarge)
        );
        assert_eq!(
            decode(&png_header(100_000, 100_000, 8, 6)),
            Err(DecodeError::ImageTooLarge)
        );
        assert!(decode(&png_finish(png_header(1, 1, 8, 6), &[0; 10000])).is_err());
        assert!(decode(&png_finish(png_header(1, 1, 8, 6), &[9, 0, 0, 0, 0])).is_err());
        let mut budget = Budget::default();
        budget.claim(MAX_BYTES).expect("limit");
        assert_eq!(budget.claim(1), Err(DecodeError::ImageTooLarge));
    }

    #[test]
    fn zlib_trailer_is_required_but_its_checksum_is_not_verified() {
        let mut zlib = deflate::zlib_compress(&[0, 1, 2, 3, 4], Level::Default);
        let len = zlib.len();
        zlib[len - 1] ^= 0xff;
        let png = |zlib: &[u8]| {
            let mut out = png_header(1, 1, 8, 6);
            chunk(&mut out, b"IDAT", zlib);
            chunk(&mut out, b"IEND", &[]);
            out
        };
        assert_eq!(
            decode(&png(&zlib))
                .expect("chunk CRCs cover the data")
                .pixels(),
            [1, 2, 3, 4]
        );
        assert!(decode(&png(&zlib[..len - 4])).is_err());
    }

    #[test]
    fn paeth_matches_specification() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for c in 0..=255u8 {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let pa = (p - i16::from(a)).abs();
                    let pb = (p - i16::from(b)).abs();
                    let pc = (p - i16::from(c)).abs();
                    let expected = if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    };
                    assert_eq!(paeth(a, b, c), expected, "{a} {b} {c}");
                }
            }
        }
    }

    #[test]
    fn png_all_filters_reconstruct_rows() {
        let rows = [
            [10u8, 20, 30, 255, 40, 50, 60, 128],
            [15, 10, 50, 200, 20, 70, 90, 100],
        ];
        for filter in 0..=4 {
            let mut scan = Vec::new();
            for (y, row) in rows.iter().enumerate() {
                scan.push(filter);
                for i in 0..row.len() {
                    let a = if i >= 4 { row[i - 4] } else { 0 };
                    let b = if y > 0 { rows[y - 1][i] } else { 0 };
                    let c = if y > 0 && i >= 4 {
                        rows[y - 1][i - 4]
                    } else {
                        0
                    };
                    let predict = match filter {
                        0 => 0,
                        1 => a,
                        2 => b,
                        3 => a.midpoint(b),
                        4 => {
                            let p = i32::from(a) + i32::from(b) - i32::from(c);
                            let (_, v) = [
                                (i32::from(a) - p).abs(),
                                (i32::from(b) - p).abs(),
                                (i32::from(c) - p).abs(),
                            ]
                            .into_iter()
                            .zip([a, b, c])
                            .min_by_key(|v| v.0)
                            .expect("three predictors");
                            v
                        }
                        _ => unreachable!(),
                    };
                    scan.push(row[i].wrapping_sub(predict));
                }
            }
            assert_eq!(
                decode(&png_finish(png_header(2, 2, 8, 6), &scan))
                    .expect("filtered PNG")
                    .pixels(),
                rows.concat()
            );
        }
    }

    #[test]
    fn png_16_bit_filters_reconstruct_rows() {
        let rows = [
            [
                0x12u8, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x21, 0x43, 0x65, 0x87, 0xa9,
                0xcb, 0xed, 0x0f,
            ],
            [
                0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc,
                0xfe, 0x10,
            ],
        ];
        for filter in 0..=4 {
            let mut scan = Vec::new();
            for (y, row) in rows.iter().enumerate() {
                scan.push(filter);
                for i in 0..row.len() {
                    let a = if i >= 8 { row[i - 8] } else { 0 };
                    let b = if y > 0 { rows[y - 1][i] } else { 0 };
                    let c = if y > 0 && i >= 8 {
                        rows[y - 1][i - 8]
                    } else {
                        0
                    };
                    let predictor = match filter {
                        0 => 0,
                        1 => a,
                        2 => b,
                        3 => a.midpoint(b),
                        4 => paeth(a, b, c),
                        _ => unreachable!(),
                    };
                    scan.push(row[i].wrapping_sub(predictor));
                }
            }
            assert_eq!(
                decode(&png_finish(png_header(2, 2, 16, 6), &scan))
                    .expect("filtered 16-bit PNG")
                    .pixels(),
                &[
                    0x12, 0x56, 0x9a, 0xde, 0x21, 0x65, 0xa9, 0xec, 0x23, 0x67, 0xab, 0xee, 0x32,
                    0x76, 0xba, 0xfd,
                ]
            );
        }
    }

    #[test]
    fn scales_16_bit_samples_to_nearest_8_bit_value() {
        assert_eq!(scale_16_to_8(0), 0);
        assert_eq!(scale_16_to_8(129), 1);
        assert_eq!(scale_16_to_8(65_535), 255);
    }

    #[test]
    fn image_rs_16_bit_apng_and_grayscale_alpha() {
        let image =
            decode(include_bytes!("../tests/images/png/apng/rgba16.png")).expect("16-bit APNG");
        assert_eq!(image.frames().len(), 3);
        for (frame, expected) in
            image
                .frames()
                .iter()
                .zip([[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]])
        {
            assert!(
                frame
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| *pixel == expected)
            );
        }
        assert_eq!(
            decode(&png_finish(png_header(2, 1, 8, 4), &[0, 20, 30, 40, 50]))
                .expect("gray alpha")
                .pixels(),
            &[20, 20, 20, 30, 40, 40, 40, 50]
        );
    }

    #[cfg(feature = "png")]
    #[test]
    fn compact_png_filters_and_reduces_channels() {
        let mut pixels = Vec::new();
        for y in 0..32 {
            for x in 0..32 {
                let shade = (x + y) as u8;
                pixels.extend_from_slice(&[shade, shade, shade, 255]);
            }
        }
        let bitmap = Bitmap::new(32, 32, pixels).unwrap();
        let normal = encode(&bitmap, Format::Png).unwrap();
        let small = encode_with_options(&bitmap, Format::Png, smallest()).unwrap();
        assert_eq!(normal[25], 0);
        assert!(small.len() <= normal.len());
        assert_eq!(crate::decode(&normal).unwrap().pixels(), bitmap.data());
        assert_eq!(crate::decode(&small).unwrap().pixels(), bitmap.data());
    }

    #[cfg(feature = "png")]
    #[test]
    fn normal_png_packs_grayscale_depths() {
        for (depth, shades) in [
            (1, &[0, 255][..]),
            (2, &[0, 85, 170, 255][..]),
            (
                4,
                &[
                    0, 17, 34, 51, 68, 85, 102, 119, 136, 153, 170, 187, 204, 221, 238, 255,
                ][..],
            ),
        ] {
            let mut pixels = Vec::new();
            for i in 0..512 {
                let shade = shades[(i * 17 + i / 7) % shades.len()];
                pixels.extend_from_slice(&[shade, shade, shade, 255]);
            }
            let bitmap = Bitmap::new(32, 16, pixels).unwrap();
            for options in [EncodeOptions::default(), smallest()] {
                let encoded = encode_with_options(&bitmap, Format::Png, options).unwrap();
                assert_eq!(encoded[24], depth);
                assert_eq!(encoded[25], 0);
                assert_eq!(crate::decode(&encoded).unwrap().pixels(), bitmap.data());
            }
        }
    }

    #[cfg(feature = "png")]
    #[test]
    fn fixed_png_filters_round_trip() {
        let mut pixels = Vec::new();
        for y in 0..8 {
            for x in 0..8 {
                pixels.extend_from_slice(&[x * 17, y * 31, (x + y) * 9, 255]);
            }
        }
        let bitmap = Bitmap::new(8, 8, pixels).unwrap();
        let row_len = 8 * 4;
        let mut scanlines = Vec::new();
        for row in bitmap.data().chunks_exact(row_len) {
            scanlines.push(0);
            scanlines.extend_from_slice(row);
        }
        for filter in 1..=4 {
            let filtered = png_filtered(&scanlines, row_len, 4, |_, _, _| filter).unwrap();
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            write_chunk(&mut png, b"IHDR", &[0, 0, 0, 8, 0, 0, 0, 8, 8, 6, 0, 0, 0]).unwrap();
            write_chunk(
                &mut png,
                b"IDAT",
                &deflate::zlib_compress(&filtered, Level::Default),
            )
            .unwrap();
            write_chunk(&mut png, b"IEND", &[]).unwrap();
            assert_eq!(crate::decode(&png).unwrap().pixels(), bitmap.data());
        }
    }

    #[cfg(feature = "png")]
    #[test]
    fn compact_png_uses_indexed_transparency() {
        let colors = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 0],
            [255, 255, 0, 128],
        ];
        let mut pixels = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                pixels.extend_from_slice(&colors[(x * 13 + y * 7 + x * y) % 4]);
            }
        }
        let bitmap = Bitmap::new(64, 64, pixels).unwrap();
        for options in [EncodeOptions::default(), smallest()] {
            let encoded = encode_with_options(&bitmap, Format::Png, options).unwrap();
            assert_eq!(encoded[25], 3);
            assert_eq!(crate::decode(&encoded).unwrap().pixels(), bitmap.data());
        }
    }

    #[cfg(feature = "png")]
    #[test]
    fn max_apng_preserves_mixed_transparent_and_opaque_frames() {
        let frames = [
            Frame::new(
                Bitmap::new(8, 8, [80, 90, 100, 0].repeat(64)).unwrap(),
                Duration::from_millis(50),
            ),
            Frame::new(
                Bitmap::new(8, 8, [10, 20, 30, 255].repeat(64)).unwrap(),
                Duration::from_millis(100),
            ),
            Frame::new(
                Bitmap::new(8, 8, [10, 20, 30, 255].repeat(64)).unwrap(),
                Duration::from_millis(150),
            ),
        ];
        let encoded =
            encode_animation_with_options(Format::Png, &frames, LoopCount::Infinite, smallest())
                .unwrap();
        let decoded = crate::decode(&encoded).unwrap();
        assert_eq!(decoded.frames().len(), frames.len());
        for (actual, expected) in decoded.frames().iter().zip(&frames) {
            assert_eq!(actual.delay(), expected.delay());
            for (actual, expected) in actual
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.pixels().as_chunks::<4>().0)
            {
                assert_eq!(actual[3], expected[3]);
                if expected[3] != 0 {
                    assert_eq!(actual, expected);
                }
            }
        }
        assert_eq!(frames[0].pixels(), [80, 90, 100, 0].repeat(64));
    }

    #[test]
    fn max_png_clears_hidden_colors() {
        let mut pixels = Vec::new();
        for i in 0..64 * 64u32 {
            let noise = i.wrapping_mul(2_654_435_761).to_le_bytes();
            pixels.extend_from_slice(&if i % 64 < 32 {
                [noise[1], noise[2], noise[3], 0]
            } else {
                [10, 20, 30, 255]
            });
        }
        let bitmap = Bitmap::new(64, 64, pixels).unwrap();
        let normal = encode(&bitmap, Format::Png).unwrap();
        assert_eq!(crate::decode(&normal).unwrap().pixels(), bitmap.data());
        let small = encode_with_options(&bitmap, Format::Png, smallest()).unwrap();
        assert!(small.len() * 4 < normal.len());
        for (actual, expected) in crate::decode(&small)
            .unwrap()
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bitmap.data().as_chunks::<4>().0)
        {
            assert_eq!(*actual, if expected[3] == 0 { [0; 4] } else { *expected });
        }
    }

    #[cfg(feature = "png")]
    #[test]
    fn apng_crops_changed_area() {
        let first = [0, 0, 0, 0].repeat(64);
        let mut second = first.clone();
        second[(3 * 8 + 5) * 4..(3 * 8 + 5) * 4 + 4].copy_from_slice(&[20, 30, 40, 255]);
        let frames = [
            Frame::new(Bitmap::new(8, 8, first).unwrap(), Duration::from_millis(50)),
            Frame::new(Bitmap::new(8, 8, second).unwrap(), Duration::from_secs(120)),
        ];
        let normal = encode_animation(Format::Png, &frames, LoopCount::Infinite).unwrap();
        let small =
            encode_animation_with_options(Format::Png, &frames, LoopCount::Infinite, smallest())
                .unwrap();
        assert!(small.len() <= normal.len());
        for encoded in [normal, small] {
            let control = encoded
                .windows(4)
                .enumerate()
                .filter(|(_, bytes)| *bytes == b"fcTL")
                .nth(1)
                .unwrap()
                .0;
            assert_eq!(
                encoded[control + 8..control + 24],
                [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 5, 0, 0, 0, 3]
            );
            let decoded = crate::decode(&encoded).unwrap();
            for (actual, expected) in decoded.frames().iter().zip(&frames) {
                assert_eq!(actual.pixels(), expected.pixels());
                assert_eq!(actual.delay(), expected.delay());
            }
        }
    }

    #[cfg(feature = "png")]
    #[test]
    fn apng_delay_keeps_representable_nanoseconds() {
        let bitmap = Bitmap::new(1, 1, vec![255, 0, 0, 255]).unwrap();
        let frame = Frame::new(bitmap, Duration::from_micros(500));
        let encoded = encode_animation(Format::Png, &[frame], LoopCount::Infinite).unwrap();
        assert_eq!(
            crate::decode(&encoded).unwrap().frames()[0].delay(),
            Duration::from_micros(500)
        );

        let frame = Frame::new(
            Bitmap::new(1, 1, vec![255, 0, 0, 255]).unwrap(),
            Duration::from_nanos(1),
        );
        assert_eq!(
            encode_animation(Format::Png, &[frame], LoopCount::Infinite),
            Err(EncodeError::InvalidTiming)
        );
    }
}

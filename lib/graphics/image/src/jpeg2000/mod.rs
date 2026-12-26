/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;

use super::color::{ColorModel, Transform};
use super::{Budget, DecodeError, Format, Image, Result, pixel_len};

mod arithmetic;
mod codestream;
mod packet;
mod wavelet;

use codestream::{Reader, decode_codestream};

struct Boxes<'a> {
    data: &'a [u8],
}
impl<'a> Boxes<'a> {
    fn next(&mut self) -> Result<Option<(&'a [u8], &'a [u8])>> {
        if self.data.is_empty() {
            return Ok(None);
        }
        let header = self.data.get(..8).ok_or(DecodeError::InvalidData)?;
        let length = u32::from_be_bytes(header[..4].try_into().expect("four bytes"));
        let (length, start) = if length == 0 {
            (self.data.len(), 8)
        } else if length == 1 {
            let extended = self.data.get(8..16).ok_or(DecodeError::InvalidData)?;
            (
                usize::try_from(u64::from_be_bytes(
                    extended.try_into().expect("eight bytes"),
                ))
                .map_err(|_| DecodeError::ImageTooLarge)?,
                16,
            )
        } else {
            (length as usize, 8)
        };
        if length < start {
            return Err(DecodeError::InvalidData);
        }
        let payload = self
            .data
            .get(start..length)
            .ok_or(DecodeError::InvalidData)?;
        self.data = &self.data[length..];
        Ok(Some((&header[4..8], payload)))
    }
}
fn word(data: &[u8]) -> Result<usize> {
    Ok(usize::from(u16::from_be_bytes(
        data.get(..2)
            .ok_or(DecodeError::InvalidData)?
            .try_into()
            .expect("two bytes"),
    )))
}

struct Palette {
    columns: usize,
    values: Vec<f64>,
}

fn palette(data: &[u8], budget: &mut Budget) -> Result<Palette> {
    let mut r = Reader::new(data);
    let entries = r.word()?;
    let columns = usize::from(r.byte()?);
    if entries == 0 || columns == 0 {
        return Err(DecodeError::InvalidData);
    }
    let depths = r.take(columns)?;
    let mut values = budget.zeroed::<f64>(entries * columns)?;
    for row in values.chunks_exact_mut(columns) {
        for (sample, &depth) in row.iter_mut().zip(depths) {
            let precision = usize::from(depth & 127) + 1;
            if precision > 38 {
                return Err(DecodeError::UnsupportedFeature);
            }
            let mut value = 0u64;
            for &byte in r.take(precision.div_ceil(8))? {
                value = (value << 8) | u64::from(byte);
            }
            let maximum = (1u64 << precision) - 1;
            value &= maximum;
            if depth & 128 != 0 {
                value ^= 1u64 << (precision - 1);
            }
            *sample = value as f64 * 255.0 / maximum as f64;
        }
    }
    if r.position != data.len() {
        return Err(DecodeError::InvalidData);
    }
    Ok(Palette { columns, values })
}

pub(super) fn decode(data: &[u8]) -> Result<Image> {
    let mut budget = Budget::default();
    budget.claim(data.len())?;
    let mut stream = data;
    let mut space = 0u32;
    let mut profile = None;
    let mut alpha = None;
    let mut premultiplied = false;
    let mut colors = Vec::new();
    let mut palette = None;
    let mut mapping = Vec::new();
    let mut dimensions = None;
    if data.starts_with(b"\0\0\0\x0cjP  \r\n\x87\n") {
        let mut boxes = Boxes { data };
        let mut found = false;
        while let Some((kind, payload)) = boxes.next()? {
            match kind {
                b"jp2c" => {
                    if found {
                        return Err(DecodeError::UnsupportedFeature);
                    }
                    stream = payload;
                    found = true;
                }
                b"jp2h" => {
                    let mut header = Boxes { data: payload };
                    while let Some((kind, payload)) = header.next()? {
                        match kind {
                            b"ihdr" => {
                                if payload.len() != 14 || payload[11] != 7 {
                                    return Err(DecodeError::InvalidHeader);
                                }
                                let height = u32::from_be_bytes(
                                    payload[..4].try_into().expect("four bytes"),
                                );
                                let width = u32::from_be_bytes(
                                    payload[4..8].try_into().expect("four bytes"),
                                );
                                dimensions =
                                    Some((width as usize, height as usize, word(&payload[8..])?));
                            }
                            b"colr" => {
                                let method = *payload.first().ok_or(DecodeError::InvalidData)?;
                                match method {
                                    1 => {
                                        space = u32::from_be_bytes(
                                            payload
                                                .get(3..7)
                                                .ok_or(DecodeError::InvalidData)?
                                                .try_into()
                                                .expect("four bytes"),
                                        )
                                    }
                                    2 | 3 => {
                                        profile =
                                            Some(payload.get(3..).ok_or(DecodeError::InvalidData)?)
                                    }
                                    _ => return Err(DecodeError::UnsupportedFeature),
                                }
                            }
                            b"cdef" => {
                                let count = word(payload)?;
                                for i in 0..count {
                                    let entry = payload
                                        .get(2 + i * 6..8 + i * 6)
                                        .ok_or(DecodeError::InvalidData)?;
                                    let index = word(entry)?;
                                    let kind = word(&entry[2..])?;
                                    let association = word(&entry[4..])?;
                                    if kind == 0 {
                                        colors.push((association, index));
                                    } else if kind == 1 || kind == 2 {
                                        if alpha.is_some() {
                                            return Err(DecodeError::UnsupportedFeature);
                                        }
                                        alpha = Some(index);
                                        premultiplied = kind == 2;
                                    }
                                }
                            }
                            b"pclr" => {
                                if palette.is_some() {
                                    return Err(DecodeError::InvalidData);
                                }
                                palette = Some(self::palette(payload, &mut budget)?);
                            }
                            b"cmap" => {
                                if !mapping.is_empty()
                                    || payload.is_empty()
                                    || payload.len() % 4 != 0
                                {
                                    return Err(DecodeError::InvalidData);
                                }
                                budget.claim(
                                    payload.len() / 4 * size_of::<(usize, Option<usize>)>(),
                                )?;
                                for entry in payload.as_chunks::<4>().0 {
                                    let column = match entry[2] {
                                        0 if entry[3] == 0 => None,
                                        1 => Some(usize::from(entry[3])),
                                        _ => return Err(DecodeError::InvalidData),
                                    };
                                    mapping.push((word(entry)?, column));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if !found {
            return Err(DecodeError::InvalidData);
        }
    }
    let decoded = decode_codestream(stream, &mut budget)?;
    let components = decoded.planes.len();
    if dimensions.is_some_and(|size| size != (decoded.width, decoded.height, components)) {
        return Err(DecodeError::InvalidHeader);
    }
    if palette.is_some() && mapping.is_empty()
        || mapping.iter().any(|&(component, column)| {
            component >= components
                || column.is_some_and(|column| palette.as_ref().is_none_or(|p| column >= p.columns))
        })
    {
        return Err(DecodeError::InvalidData);
    }
    let channels = if mapping.is_empty() {
        components
    } else {
        mapping.len()
    };
    if space == 0 && decoded.subsampled {
        space = 18;
    }
    let model = if let Some(profile) = profile {
        match profile.get(16..20) {
            Some(b"GRAY") => ColorModel::Gray,
            Some(b"CMYK") => ColorModel::Cmyk,
            _ => ColorModel::Rgb,
        }
    } else {
        match space {
            17 => ColorModel::Gray,
            12 => ColorModel::Cmyk,
            0 => match channels {
                1 | 2 => ColorModel::Gray,
                3 => ColorModel::Rgb,
                4 => ColorModel::Cmyk,
                _ => return Err(DecodeError::UnsupportedFeature),
            },
            16 | 18 => ColorModel::Rgb,
            _ => return Err(DecodeError::UnsupportedFeature),
        }
    };
    let count = match model {
        ColorModel::Gray => 1,
        ColorModel::Rgb => 3,
        ColorModel::Cmyk => 4,
    };
    if alpha.is_none() && channels == count + 1 {
        alpha = Some(count);
    }
    if channels != count + usize::from(alpha.is_some()) || alpha.is_some_and(|i| i >= channels) {
        return Err(DecodeError::InvalidData);
    }
    if colors.is_empty() {
        for i in 0..channels {
            if Some(i) != alpha {
                colors.push((colors.len() + 1, i));
            }
        }
    }
    colors.sort_unstable();
    if colors.len() != count || colors.iter().any(|(_, i)| *i >= channels) {
        return Err(DecodeError::InvalidData);
    }
    let transform = profile.and_then(|p| Transform::icc(p, model));
    let mut pixels =
        budget.zeroed::<u8>(pixel_len(decoded.width as u32, decoded.height as u32)?)?;
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let sample = |component: usize| {
            let (component, column) = mapping.get(component).copied().unwrap_or((component, None));
            let maximum = ((1u64 << decoded.precision[component]) - 1) as f64;
            let (dx, dy) = decoded.sampling[component];
            let (cx0, cy0) = (decoded.origin.0.div_ceil(dx), decoded.origin.1.div_ceil(dy));
            let cx = (decoded.origin.0 + index % decoded.width) / dx;
            let cy = (decoded.origin.1 + index / decoded.width) / dy;
            let width = (decoded.origin.0 + decoded.width).div_ceil(dx) - cx0;
            let height = (decoded.origin.1 + decoded.height).div_ceil(dy) - cy0;
            let value = if width == 0 || height == 0 || space == 18 && (cx < cx0 || cy < cy0) {
                0.0
            } else {
                decoded.planes[component][(cy.max(cy0) - cy0) * width + cx.max(cx0) - cx0]
            };
            if let Some(column) = column {
                let palette = palette.as_ref().expect("validated palette");
                let row = (value as usize).min(palette.values.len() / palette.columns - 1);
                palette.values[row * palette.columns + column]
            } else {
                (value * 255.0 / maximum).clamp(0.0, 255.0)
            }
        };
        // Keep the original precision until associated alpha has been divided out.
        let alpha = alpha.map_or(255.0, sample);
        let factor = if !premultiplied {
            1.0
        } else if alpha == 0.0 {
            0.0
        } else {
            255.0 / alpha
        };
        let mut values = [0u8; 4];
        for (i, &(_, component)) in colors.iter().enumerate() {
            values[i] = (sample(component) * factor + 0.5) as u8;
        }
        let rgb = match model {
            ColorModel::Gray => [values[0]; 3],
            ColorModel::Rgb if space == 18 => {
                let y = f64::from(values[0]);
                let cb = f64::from(values[1]) - 128.0;
                let cr = f64::from(values[2]) - 128.0;
                [
                    y + 1.402 * cr,
                    y - 0.344_136 * cb - 0.714_136 * cr,
                    y + 1.772 * cb,
                ]
                .map(|v| (v + 0.5).clamp(0.0, 255.0) as u8)
            }
            ColorModel::Rgb => [values[0], values[1], values[2]],
            ColorModel::Cmyk => match &transform {
                Some(t) => t.cmyk(values),
                None => core::array::from_fn(|i| {
                    ((u16::from(255 - values[i]) * u16::from(255 - values[3]) + 127) / 255) as u8
                }),
            },
        };
        *pixel = [rgb[0], rgb[1], rgb[2], (alpha + 0.5) as u8];
    }
    if model != ColorModel::Cmyk
        && let Some(t) = transform
    {
        t.apply(&mut pixels);
    }
    Ok(Image::still(
        Format::Jpeg2000,
        decoded.width as u32,
        decoded.height as u32,
        pixels,
    ))
}

// MARK: Tests
#[cfg(test)]
mod tests;

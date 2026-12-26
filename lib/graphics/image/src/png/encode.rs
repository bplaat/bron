/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec;
use alloc::vec::Vec;
use core::iter;
use core::time::Duration;

use deflate::Level;

use super::{chunk, chunk_crc, paeth};
use crate::{Bitmap, Compression, EncodeError, Frame, LoopCount, Reader};

pub(super) fn write_chunk(
    out: &mut Vec<u8>,
    kind: &[u8; 4],
    data: &[u8],
) -> Result<(), EncodeError> {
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
        lookup[crate::encoder::palette_slot(&lookup, key)] =
            (u64::from(key) << 9) | (index as u64 + 1);
    }
    lookup
}

pub(super) fn png_palette<'a>(bitmaps: impl Iterator<Item = &'a Bitmap>) -> Option<Vec<[u8; 4]>> {
    let mut palette = Vec::with_capacity(256);
    let mut lookup = [0u64; 512];
    for bitmap in bitmaps {
        for pixel in bitmap.data.as_chunks::<4>().0 {
            let key = u32::from_be_bytes(*pixel);
            let slot = crate::encoder::palette_slot(&lookup, key);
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

pub(super) fn png_transparent_key<'a>(
    bitmaps: impl Iterator<Item = &'a Bitmap> + Clone,
) -> Option<[u8; 3]> {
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

pub(super) fn png_filtered(
    raw: &[u8],
    row_len: usize,
    bpp: usize,
    mut choose: impl FnMut(&[u8], &[u8], &[u8]) -> u8,
) -> Result<Vec<u8>, EncodeError> {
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
    (lookup[crate::encoder::palette_slot(lookup, u32::from_be_bytes(*pixel))] - 1) as u8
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
) -> Result<Vec<u8>, EncodeError> {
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

pub(crate) fn encode(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[Frame])>,
    compression: Compression,
    text: &[(&str, &str)],
) -> Result<Vec<u8>, EncodeError> {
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
fn text_chunks(text: &[(&str, &str)]) -> Result<Vec<u8>, EncodeError> {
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
fn crunch_streams(png: &[u8]) -> Result<Vec<u8>, EncodeError> {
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

pub(super) struct EncodeFrame<'a> {
    pub(super) bitmap: &'a Bitmap,
    pub(super) delay: Duration,
}

fn encode_smallest(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[Frame])>,
    compression: Compression,
) -> Result<Vec<u8>, EncodeError> {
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
) -> Result<Vec<u8>, EncodeError> {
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

pub(super) fn encode_png_variant(
    bitmap: &Bitmap,
    animation: Option<(LoopCount, &[EncodeFrame<'_>])>,
    compression: Compression,
    palette: Option<&[[u8; 4]]>,
    transparent_key: Option<[u8; 3]>,
) -> Result<Vec<u8>, EncodeError> {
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
                Some(crate::encoder::crop_changed(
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

pub(crate) fn encode_animation(
    frames: &[Frame],
    loop_count: LoopCount,
    compression: Compression,
    text: &[(&str, &str)],
) -> Result<Vec<u8>, EncodeError> {
    encode(
        &frames[0].bitmap,
        Some((loop_count, frames)),
        compression,
        text,
    )
}

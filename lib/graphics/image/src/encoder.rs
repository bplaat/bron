/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;
use core::fmt::{self, Display, Formatter};

use super::{Bitmap, Format, Frame, LoopCount};

// Checks that every alpha has all `bits` set: 255 for fully opaque, 0x80 for at least 128.
// Reduce alpha in independent batches so LLVM can vectorize the scan while
// still stopping early on images with transparency.
#[cfg(any(feature = "bmp", feature = "gif", feature = "jpeg", feature = "tga"))]
pub(super) fn is_opaque(pixels: &[[u8; 4]], bits: u8) -> bool {
    pixels
        .chunks(256)
        .all(|block| block.iter().fold(bits, |alpha, pixel| alpha & pixel[3]) == bits)
}

// Open addressing for exact palettes of at most 256 RGBA or RGB colors.
#[cfg(any(feature = "bmp", feature = "png", feature = "tga"))]
pub(super) fn palette_slot(lookup: &[u64; 512], key: u32) -> usize {
    let mut slot = (key.wrapping_mul(0x9e37_79b1) >> 23) as usize;
    while lookup[slot] != 0 && lookup[slot] >> 9 != u64::from(key) {
        slot = (slot + 1) & (lookup.len() - 1);
    }
    slot
}

/// The encoding time and file size tradeoff.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Compression {
    /// Write pixels without compression. GIF still needs a palette and JPEG stays lossy.
    None,
    /// Apply useful size optimizations without searching many alternatives.
    #[default]
    Normal,
    /// Try additional representations and return the smallest candidate.
    Max,
}

/// Options for raster encoding.
#[derive(Clone, Copy, Debug)]
pub struct EncodeOptions<'a> {
    /// Encoding time and file size tradeoff.
    pub compression: Compression,
    /// JPEG quality from 1 to 100. Ignored by other formats.
    pub jpeg_quality: u8,
    /// PNG/APNG text entries as keyword and text pairs. Ignored by other formats.
    pub png_text: &'a [(&'a str, &'a str)],
    /// TGA: always write 32-bit pixels with an alpha channel, also for opaque images. Ignored by
    /// other formats.
    pub tga_alpha: bool,
}

impl Default for EncodeOptions<'_> {
    fn default() -> Self {
        Self {
            compression: Compression::default(),
            jpeg_quality: 85,
            png_text: &[],
            tga_alpha: false,
        }
    }
}

/// A failure to encode an image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncodeError {
    /// Dimensions are zero or outside the chosen format's limits.
    InvalidDimensions,
    /// Pixel data does not match the dimensions.
    InvalidPixels,
    /// The format does not support animation.
    UnsupportedAnimation,
    /// The format does not have an encoder.
    UnsupportedFormat,
    /// JPEG requires fully opaque pixels.
    AlphaUnsupported,
    /// A delay or loop count cannot be represented by the format.
    InvalidTiming,
    /// JPEG quality must be between 1 and 100.
    InvalidQuality,
    /// A PNG text keyword must be 1 to 79 printable Latin-1 characters.
    InvalidText,
    /// Output exceeds the supported size or an allocation failed.
    ImageTooLarge,
}

impl Display for EncodeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidDimensions => "invalid image dimensions",
            Self::InvalidPixels => "pixel data does not match image dimensions",
            Self::UnsupportedAnimation => "format does not support animation",
            Self::UnsupportedFormat => "format does not have an encoder",
            Self::AlphaUnsupported => "JPEG requires opaque pixels",
            Self::InvalidTiming => "animation timing is outside format limits",
            Self::InvalidQuality => "JPEG quality must be between 1 and 100",
            Self::InvalidText => "PNG text keyword is not 1 to 79 printable Latin-1 characters",
            Self::ImageTooLarge => "image exceeds encoding resource limits",
        })
    }
}

impl core::error::Error for EncodeError {}

pub(super) fn validate_pixels(width: u32, height: u32, data: &[u8]) -> Result<(), EncodeError> {
    if width == 0 || height == 0 {
        return Err(EncodeError::InvalidDimensions);
    }
    let len = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|n| n.checked_mul(4))
        .ok_or(EncodeError::ImageTooLarge)?;
    if len > 1024 * 1024 * 1024 {
        return Err(EncodeError::ImageTooLarge);
    }
    if usize::try_from(len).ok() != Some(data.len()) {
        return Err(EncodeError::InvalidPixels);
    }
    Ok(())
}

// MARK: Encoder

/// Encodes a single RGBA8 bitmap with default options.
pub fn encode(bitmap: &Bitmap, format: Format) -> Result<Vec<u8>, EncodeError> {
    encode_with_options(bitmap, format, EncodeOptions::default())
}

/// Encodes a single RGBA8 bitmap.
pub fn encode_with_options(
    bitmap: &Bitmap,
    format: Format,
    options: EncodeOptions<'_>,
) -> Result<Vec<u8>, EncodeError> {
    validate_pixels(bitmap.width, bitmap.height, &bitmap.data)?;
    match format {
        #[cfg(feature = "bmp")]
        Format::Bmp => super::bmp::encode(bitmap, options.compression),
        #[cfg(feature = "gif")]
        Format::Gif => super::gif::encode_bitmap(bitmap, options.compression),
        #[cfg(feature = "ico")]
        Format::Ico => Err(EncodeError::UnsupportedFormat),
        #[cfg(feature = "jpeg")]
        Format::Jpeg => super::jpeg::encode(bitmap, options.jpeg_quality, options.compression),
        #[cfg(feature = "png")]
        Format::Png => super::png::encode(bitmap, None, options.compression, options.png_text),
        #[cfg(feature = "qoi")]
        Format::Qoi => super::qoi::encode(bitmap, options.compression),
        #[cfg(feature = "tga")]
        Format::Tga => super::tga::encode(bitmap, options.compression, options.tga_alpha),
        #[allow(unreachable_patterns)]
        _ => {
            let _ = options;
            Err(EncodeError::UnsupportedFormat)
        }
    }
}

/// Encodes complete canvas frames as GIF or APNG.
pub fn encode_animation(
    format: Format,
    frames: &[Frame],
    loop_count: LoopCount,
) -> Result<Vec<u8>, EncodeError> {
    encode_animation_with_options(format, frames, loop_count, EncodeOptions::default())
}

/// Encodes complete canvas frames as GIF or APNG with the requested options.
pub fn encode_animation_with_options(
    format: Format,
    frames: &[Frame],
    _loop_count: LoopCount,
    options: EncodeOptions<'_>,
) -> Result<Vec<u8>, EncodeError> {
    let first = frames.first().ok_or(EncodeError::InvalidDimensions)?;
    let width = first.bitmap.width;
    let height = first.bitmap.height;
    for frame in frames {
        if frame.bitmap.width != width || frame.bitmap.height != height {
            return Err(EncodeError::InvalidDimensions);
        }
        validate_pixels(width, height, &frame.bitmap.data)?;
    }
    match format {
        #[cfg(feature = "gif")]
        Format::Gif => super::gif::encode(frames, _loop_count, options.compression),
        #[cfg(feature = "png")]
        Format::Png => {
            super::png::encode_animation(frames, _loop_count, options.compression, options.png_text)
        }
        #[allow(unreachable_patterns)]
        _ => {
            let _ = options;
            Err(EncodeError::UnsupportedAnimation)
        }
    }
}

// Crops `current` to the rectangle that differs from `previous`, returning its offset.
#[cfg(any(feature = "gif", feature = "png"))]
pub(super) fn crop_changed(
    previous: &Bitmap,
    current: &Bitmap,
) -> Result<(u32, u32, Bitmap), EncodeError> {
    let width = current.width as usize;
    let mut left = width;
    let mut top = current.height as usize;
    let mut right = 0;
    let mut bottom = 0;
    // Whole rows compare as a vectorized memcmp, only changed rows are searched per pixel.
    for (y, (a, b)) in previous
        .data
        .chunks_exact(width * 4)
        .zip(current.data.chunks_exact(width * 4))
        .enumerate()
    {
        if a == b {
            continue;
        }
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        let changed = |(p, q): (&[u8; 4], &[u8; 4])| p != q;
        left = left.min(a.iter().zip(b).position(changed).unwrap_or(width));
        right = right.max(a.iter().zip(b).rposition(changed).map_or(0, |x| x + 1));
        top = top.min(y);
        bottom = y + 1;
    }
    if left == width {
        (left, top, right, bottom) = (0, 0, 1, 1);
    }
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact((right - left) * (bottom - top) * 4)
        .map_err(|_| EncodeError::ImageTooLarge)?;
    for y in top..bottom {
        let start = (y * width + left) * 4;
        pixels.extend_from_slice(&current.data[start..start + (right - left) * 4]);
    }
    Ok((
        left as u32,
        top as u32,
        Bitmap::new((right - left) as u32, (bottom - top) as u32, pixels)?,
    ))
}

// MARK: Tests
#[cfg(all(
    test,
    any(
        feature = "bmp",
        feature = "gif",
        feature = "jpeg",
        feature = "png",
        feature = "qoi",
        feature = "tga"
    )
))]
mod tests {
    use super::*;

    #[cfg(any(feature = "bmp", feature = "gif", feature = "jpeg", feature = "tga"))]
    #[test]
    fn opacity_checks_every_alpha_including_the_tail() {
        let mut pixels = [[0, 1, 2, 255]; 513];
        assert!(is_opaque(&pixels, 255));
        for index in [0, 255, 256, 511, 512] {
            pixels[index][3] = 254;
            assert!(!is_opaque(&pixels, 255));
            assert!(is_opaque(&pixels, 0x80));
            pixels[index][3] = 127;
            assert!(!is_opaque(&pixels, 0x80));
            pixels[index][3] = 255;
        }
    }

    #[cfg(any(
        feature = "bmp",
        feature = "gif",
        feature = "jpeg",
        feature = "png",
        feature = "qoi",
        feature = "tga"
    ))]
    #[test]
    #[allow(clippy::single_element_loop)] // A single codec feature leaves one format.
    fn normal_style_encodes_supported_formats() {
        let bitmap = Bitmap::new(4, 4, [64, 128, 192, 255].repeat(16)).unwrap();
        for format in [
            #[cfg(feature = "bmp")]
            Format::Bmp,
            #[cfg(feature = "gif")]
            Format::Gif,
            #[cfg(feature = "jpeg")]
            Format::Jpeg,
            #[cfg(feature = "png")]
            Format::Png,
            #[cfg(feature = "qoi")]
            Format::Qoi,
            #[cfg(feature = "tga")]
            Format::Tga,
        ] {
            let encoded = encode(&bitmap, format).unwrap();
            let decoded = crate::decode(&encoded).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (4, 4));
        }
    }

    #[cfg(any(
        feature = "bmp",
        feature = "gif",
        feature = "jpeg",
        feature = "png",
        feature = "qoi",
        feature = "tga"
    ))]
    #[test]
    #[allow(clippy::single_element_loop)] // A single codec feature leaves one format.
    fn max_style_does_not_exceed_normal_size() {
        let mut pixels = Vec::new();
        for y in 0..32u8 {
            for x in 0..32u8 {
                pixels.extend_from_slice(&[x, y, x ^ y, 255]);
            }
        }
        for bitmap in [
            Bitmap::new(32, 32, pixels).unwrap(),
            Bitmap::new(32, 32, [255, 0, 0, 255].repeat(1024)).unwrap(),
        ] {
            for format in [
                #[cfg(feature = "bmp")]
                Format::Bmp,
                #[cfg(feature = "gif")]
                Format::Gif,
                #[cfg(feature = "jpeg")]
                Format::Jpeg,
                #[cfg(feature = "png")]
                Format::Png,
                #[cfg(feature = "qoi")]
                Format::Qoi,
                #[cfg(feature = "tga")]
                Format::Tga,
            ] {
                let normal = encode(&bitmap, format).unwrap();
                let max = encode_with_options(
                    &bitmap,
                    format,
                    EncodeOptions {
                        compression: Compression::Max,
                        ..EncodeOptions::default()
                    },
                )
                .unwrap();
                assert!(max.len() <= normal.len(), "{format:?}");
            }
        }
    }

    #[cfg(any(feature = "bmp", feature = "png", feature = "qoi", feature = "tga"))]
    #[test]
    #[allow(clippy::single_element_loop)] // A single codec feature leaves one format.
    fn no_compression_round_trips_without_shrinking() {
        // Odd row widths exercise both BMP padding and the tail of vectorized loops.
        let flat = Bitmap::new(33, 32, [40, 40, 40, 255].repeat(33 * 32)).unwrap();
        let mut pixels = [255, 0, 0, 255].repeat(33 * 32);
        *pixels.last_mut().unwrap() = 0;
        let transparent = Bitmap::new(33, 32, pixels).unwrap();
        let none = EncodeOptions {
            compression: Compression::None,
            ..EncodeOptions::default()
        };
        for format in [
            #[cfg(feature = "bmp")]
            Format::Bmp,
            #[cfg(feature = "png")]
            Format::Png,
            #[cfg(feature = "qoi")]
            Format::Qoi,
            #[cfg(feature = "tga")]
            Format::Tga,
        ] {
            for (bitmap, bytes_per_pixel) in [(&flat, 3), (&transparent, 4)] {
                let encoded = encode_with_options(bitmap, format, none).unwrap();
                assert_eq!(
                    crate::decode(&encoded).unwrap().pixels(),
                    bitmap.data(),
                    "{format:?}"
                );
                // Every pixel is stored in full, so the file is at least the raw pixel size
                assert!(encoded.len() >= 33 * 32 * bytes_per_pixel, "{format:?}");
                assert!(
                    encoded.len() >= encode(bitmap, format).unwrap().len(),
                    "{format:?}"
                );
            }
        }
    }

    #[cfg(any(feature = "bmp", feature = "png", feature = "qoi", feature = "tga"))]
    #[test]
    #[allow(clippy::single_element_loop)] // A single codec feature leaves one format.
    fn lossless_round_trip() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 12, 34, 56, 255,
        ];
        let bitmap = Bitmap::new(2, 2, pixels.clone()).unwrap();
        for format in [
            #[cfg(feature = "bmp")]
            Format::Bmp,
            #[cfg(feature = "png")]
            Format::Png,
            #[cfg(feature = "qoi")]
            Format::Qoi,
            #[cfg(feature = "tga")]
            Format::Tga,
        ] {
            let decoded = crate::decode(&encode(&bitmap, format).unwrap()).unwrap();
            assert_eq!(decoded.pixels(), pixels);
        }
    }

    #[cfg(any(feature = "gif", feature = "png"))]
    #[test]
    #[allow(clippy::single_element_loop)] // A single codec feature leaves one format.
    fn animation_round_trip() {
        let frames = [
            Frame::new(
                Bitmap::new(1, 1, vec![255, 0, 0, 255]).unwrap(),
                core::time::Duration::from_millis(100),
            ),
            Frame::new(
                Bitmap::new(1, 1, vec![0, 255, 0, 255]).unwrap(),
                core::time::Duration::from_millis(200),
            ),
        ];
        for format in [
            #[cfg(feature = "gif")]
            Format::Gif,
            #[cfg(feature = "png")]
            Format::Png,
        ] {
            let decoded =
                crate::decode(&encode_animation(format, &frames, LoopCount::Finite(3)).unwrap())
                    .unwrap();
            assert_eq!(decoded.frames().len(), 2);
            assert_eq!(decoded.loop_count(), LoopCount::Finite(3));
            assert_eq!(decoded.frames()[0].delay(), frames[0].delay());
            assert_eq!(decoded.frames()[1].delay(), frames[1].delay());
            assert_eq!(decoded.frames()[0].pixels(), frames[0].pixels());
            assert_eq!(decoded.frames()[1].pixels(), frames[1].pixels());
        }
    }
}

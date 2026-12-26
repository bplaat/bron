/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::decode::{Bits, Huffman, decode};
use super::encode::{JpegPlanes, JpegTables, jpeg_optimized_huffman, jpeg_write};
use super::idct::{idct, idct_table};
use crate::metadata::orient;
use crate::{
    Bitmap, Budget, Compression, EncodeError, EncodeOptions, Format, Reader, encode,
    encode_with_options,
};

fn smallest() -> EncodeOptions<'static> {
    EncodeOptions {
        compression: Compression::Max,
        ..EncodeOptions::default()
    }
}

#[test]
fn jpeg_simple_orientations_reuse_pixel_buffer() {
    for orientation in 2..=4 {
        let pixels = (0..16).collect::<Vec<u8>>();
        let original = pixels.as_ptr();
        let mut budget = Budget::default();
        let (width, height, result) =
            orient(2, 2, pixels, orientation, &mut budget).expect("orientation");
        assert_eq!((width, height), (2, 2));
        assert_eq!(result.as_ptr(), original);
        assert_eq!(budget.used, 0);
    }
}

#[test]
fn huffman_decodes_lookup_and_long_codes_until_a_marker() {
    // One code per length: symbol `s` is `s` one bits followed by a zero bit.
    let mut table = vec![1u8; 16];
    table.extend(0..16u8);
    let huffman = Huffman::read(&mut Reader::new(&table)).expect("Huffman table");
    let symbols = [15u8, 0, 9, 8, 10, 3, 14, 1];
    let mut stream = Vec::new();
    for &symbol in &symbols {
        stream.extend(core::iter::repeat_n(1, symbol as usize));
        stream.push(0);
    }
    stream.resize(stream.len().next_multiple_of(8), 1);
    let mut data = Vec::new();
    for byte in stream.chunks(8) {
        let byte = byte.iter().fold(0u8, |byte, bit| byte << 1 | bit);
        data.push(byte);
        if byte == 0xff {
            data.push(0);
        }
    }
    data.extend_from_slice(&[0xff, 0xd9]);
    let mut r = Reader::new(&data);
    let mut bits = Bits::new(&mut r);
    for symbol in symbols {
        assert_eq!(huffman.symbol(&mut bits), Ok(symbol));
    }
    assert_eq!(bits.align(), Ok(()));
    assert_eq!(r.remaining(), 2);
    let mut r = Reader::new(&data[data.len() - 2..]);
    assert!(huffman.symbol(&mut Bits::new(&mut r)).is_err());
}

#[test]
fn idct_matches_reference_transform() {
    let mut state = 0x1234_5678u32;
    let mut quant = [0u16; 64];
    for q in &mut quant {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *q = (state >> 24) as u16 % 16 + 1;
    }
    for _ in 0..64 {
        let mut block = [0i32; 64];
        for value in &mut block {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *value = (state >> 25) as i32 % 32 - 16;
        }
        let mut actual = [0u8; 64];
        idct(&block, &idct_table(&quant), &mut actual, 8);
        for (i, actual) in actual.into_iter().enumerate() {
            let (x, y) = ((i % 8) as f64, (i / 8) as f64);
            let mut sum = 0.0;
            for (k, &value) in block.iter().enumerate() {
                let (u, v) = ((k % 8) as f64, (k / 8) as f64);
                let scale = |n: f64| {
                    if n == 0.0 {
                        core::f64::consts::FRAC_1_SQRT_2
                    } else {
                        1.0
                    }
                };
                sum += scale(u)
                    * scale(v)
                    * f64::from(value * i32::from(quant[k]))
                    * ((2.0 * x + 1.0) * u * core::f64::consts::PI / 16.0).cos()
                    * ((2.0 * y + 1.0) * v * core::f64::consts::PI / 16.0).cos();
            }
            let expected = (sum / 4.0 + 128.0).round().clamp(0.0, 255.0) as u8;
            assert!(actual.abs_diff(expected) <= 1, "{actual} vs {expected}");
        }
    }
}

#[test]
fn jpeg_applies_all_exif_orientations() {
    let jpeg = include_bytes!("../../tests/images/jpeg/progressive/test.jpg");
    let base = decode(jpeg).expect("base JPEG");
    let base_width = base.width();
    let base_height = base.height();
    for little in [false, true] {
        for orientation in 1u16..=8 {
            let short = |v: u16| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            let long = |v: u32| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            let mut exif = b"Exif\0\0".to_vec();
            exif.extend_from_slice(if little { b"II" } else { b"MM" });
            exif.extend_from_slice(&short(42));
            exif.extend_from_slice(&long(8));
            exif.extend_from_slice(&short(1));
            exif.extend_from_slice(&short(0x112));
            exif.extend_from_slice(&short(3));
            exif.extend_from_slice(&long(1));
            exif.extend_from_slice(&short(orientation));
            exif.extend_from_slice(&short(0));
            exif.extend_from_slice(&long(0));
            let mut data = vec![255, 216, 255, 225];
            data.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
            data.extend_from_slice(&exif);
            data.extend_from_slice(&jpeg[2..]);
            let image = decode(&data).expect("oriented JPEG");
            let (w, h) = if orientation >= 5 {
                (base_height, base_width)
            } else {
                (base_width, base_height)
            };
            assert_eq!((image.width(), image.height()), (w, h));
            for y in 0..h {
                for x in 0..w {
                    let (sx, sy) = match orientation {
                        1 => (x, y),
                        2 => (base_width - 1 - x, y),
                        3 => (base_width - 1 - x, base_height - 1 - y),
                        4 => (x, base_height - 1 - y),
                        5 => (y, x),
                        6 => (y, base_height - 1 - x),
                        7 => (base_width - 1 - y, base_height - 1 - x),
                        8 => (base_width - 1 - y, x),
                        _ => unreachable!(),
                    };
                    let src = ((sy * base_width + sx) * 4) as usize;
                    let dst = ((y * w + x) * 4) as usize;
                    assert_eq!(&image.pixels()[dst..dst + 4], &base.pixels()[src..src + 4]);
                }
            }
        }
    }
}

#[cfg(feature = "jpeg")]
#[test]
fn jpeg_rejects_alpha() {
    let bitmap = Bitmap::new(1, 1, vec![255, 0, 0, 128]).unwrap();
    assert_eq!(
        encode(&bitmap, Format::Jpeg),
        Err(EncodeError::AlphaUnsupported)
    );
}

#[cfg(feature = "jpeg")]
#[test]
fn jpeg_encodes_opaque_pixels() {
    let bitmap = Bitmap::new(8, 8, [64, 128, 192, 255].repeat(64)).unwrap();
    let decoded = crate::decode(&encode(&bitmap, Format::Jpeg).unwrap()).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (8, 8));
    for pixel in decoded.pixels().as_chunks::<4>().0 {
        assert!(pixel[0].abs_diff(64) < 8);
        assert!(pixel[1].abs_diff(128) < 8);
        assert!(pixel[2].abs_diff(192) < 8);
        assert_eq!(pixel[3], 255);
    }

    let mut pixels = Vec::new();
    for y in 0..24u8 {
        for x in 0..37u8 {
            pixels.extend_from_slice(&[x * 6, y * 10, 255 - x * 3 - y * 4, 255]);
        }
    }
    let bitmap = Bitmap::new(37, 24, pixels).unwrap();
    for options in [EncodeOptions::default(), smallest()] {
        let encoded = encode_with_options(&bitmap, Format::Jpeg, options).unwrap();
        let decoded = crate::decode(&encoded).unwrap();
        let error = decoded
            .pixels()
            .iter()
            .zip(bitmap.data())
            .map(|(&actual, &expected)| u32::from(actual.abs_diff(expected)))
            .sum::<u32>();
        assert!(error < bitmap.data().len() as u32 * 2, "{error}");
    }
}

#[cfg(feature = "jpeg")]
#[test]
fn compact_jpeg_preserves_quality_setting() {
    let bitmap = Bitmap::new(32, 32, [64, 128, 192, 255].repeat(1024)).unwrap();
    let fast = encode(&bitmap, Format::Jpeg).unwrap();
    let small = encode_with_options(&bitmap, Format::Jpeg, smallest()).unwrap();
    assert!(small.len() <= fast.len());
    let decoded = crate::decode(&small).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (32, 32));
}

#[test]
fn optimized_huffman_limits_code_lengths() {
    let mut frequencies = [0u32; 257];
    let (mut previous, mut current) = (1u32, 1u32);
    for count in frequencies.iter_mut().take(30) {
        *count = current;
        (previous, current) = (current, previous + current);
    }
    let table = jpeg_optimized_huffman(frequencies);
    assert_eq!(table.values.len(), 30);
    assert_eq!(
        table
            .lengths
            .iter()
            .map(|&count| usize::from(count))
            .sum::<usize>(),
        30
    );
    for &(code, length) in &table.codes[..30] {
        assert!((1..=16).contains(&length));
        assert_ne!(u32::from(code), (1u32 << length) - 1);
    }

    let mut state = 7u32;
    for _ in 0..64 {
        let mut frequencies = [0u32; 257];
        for count in frequencies.iter_mut().take(162) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *count = if state & 3 == 0 { 0 } else { state % 1024 + 1 };
        }
        frequencies[0] = 1;
        let table = jpeg_optimized_huffman(frequencies);
        assert_eq!(
            table
                .lengths
                .iter()
                .map(|&count| usize::from(count))
                .sum::<usize>(),
            table.values.len()
        );
        for (symbol, &count) in frequencies.iter().enumerate().take(162) {
            if count != 0 {
                let (code, length) = table.codes[symbol];
                assert!((1..=16).contains(&length));
                assert_ne!(u32::from(code), (1u32 << length) - 1);
            }
        }
    }
}

#[test]
fn jpeg_high_quality_checkerboard_decodes() {
    let mut pixels = Vec::new();
    for y in 0..17 {
        for x in 0..19 {
            let color = if (x + y) % 2 == 0 { 0 } else { 255 };
            pixels.extend_from_slice(&[color, 255 - color, color, 255]);
        }
    }
    let bitmap = Bitmap::new(19, 17, pixels).unwrap();
    let tables = JpegTables::new(100);
    let planes = JpegPlanes::new(&bitmap, false);
    for sampling in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        let blocks = planes.blocks(sampling.0, sampling.1, &tables);
        let decoded = crate::decode(&jpeg_write(19, 17, false, sampling, &tables, &blocks));
        assert_eq!(decoded.unwrap().pixels().len(), 19 * 17 * 4);
    }
    let gray = Bitmap::new(19, 17, [127, 127, 127, 255].repeat(19 * 17)).unwrap();
    let blocks = JpegPlanes::new(&gray, true).blocks(1, 1, &tables);
    let decoded = crate::decode(&jpeg_write(19, 17, true, (1, 1), &tables, &blocks)).unwrap();
    assert_eq!(decoded.pixels(), [127, 127, 127, 255].repeat(19 * 17));
    for compression in [Compression::Normal, Compression::Max] {
        let encoded = encode_with_options(
            &bitmap,
            Format::Jpeg,
            EncodeOptions {
                compression,
                jpeg_quality: 100,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
        let decoded = crate::decode(&encoded).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (19, 17));
    }
}

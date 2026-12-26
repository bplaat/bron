/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use core::iter;
use core::time::Duration;

use deflate::Level;

use super::decode::{BlendOp, ColorType, DisposeOp, InterlaceMethod, decode, scale_16_to_8};
use super::encode::{
    EncodeFrame, encode_png_variant, png_filtered, png_palette, png_transparent_key, write_chunk,
};
use super::{chunk_crc, paeth};
use crate::{
    Bitmap, Budget, Compression, DecodeError, EncodeError, EncodeOptions, Format, Frame, LoopCount,
    encode, encode_animation, encode_animation_with_options, encode_with_options, pixel_len,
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
        encode_animation_with_options(Format::Png, &frames, LoopCount::Infinite, options).unwrap();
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
            0x12u8, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x21, 0x43, 0x65, 0x87, 0xa9, 0xcb,
            0xed, 0x0f,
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
                0x12, 0x56, 0x9a, 0xde, 0x21, 0x65, 0xa9, 0xec, 0x23, 0x67, 0xab, 0xee, 0x32, 0x76,
                0xba, 0xfd,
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
        decode(include_bytes!("../../tests/images/png/apng/rgba16.png")).expect("16-bit APNG");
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

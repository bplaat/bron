/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

#[test]
fn jp2_and_raw_codestreams_decode() {
    let jp2 = crate::decode(include_bytes!("../../tests/images/jpeg2000/rgb.jp2")).expect("JP2");
    let raw =
        crate::decode(include_bytes!("../../tests/images/jpeg2000/rgb.j2k")).expect("codestream");
    assert_eq!(jp2, raw);
    assert_eq!(jp2.format(), Format::Jpeg2000);
    assert_eq!((jp2.width(), jp2.height()), (32, 32));
    assert_eq!(jp2.frames().len(), 1);
    assert!(!jp2.is_animated());
    for y in 0..32 {
        for x in 0..32 {
            let offset = (y * 32 + x) * 4;
            assert_eq!(
                &jp2.pixels()[offset..offset + 4],
                &[x as u8 * 8, y as u8 * 8, (x + y) as u8 * 4, 255]
            );
        }
    }
}

#[test]
fn tiles_layers_and_progression_orders_preserve_pixels() {
    let expected =
        crate::decode(include_bytes!("../../tests/images/jpeg2000/rgb.jp2")).expect("RGB");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images/jpeg2000");
    for name in ["tiles", "layers", "rlcp", "rpcl", "pcrl", "cprl"] {
        let data = std::fs::read(root.join(format!("{name}.jp2"))).expect("fixture");
        let actual = crate::decode(&data).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(actual.pixels(), expected.pixels(), "{name}");
    }
    let odd = crate::decode(include_bytes!("../../tests/images/jpeg2000/odd.jp2"))
        .expect("odd tiled JPEG 2000");
    assert_eq!((odd.width(), odd.height()), (19, 13));
    for y in 0..13 {
        for x in 0..19 {
            let index = (y * 19 + x) * 4;
            assert_eq!(
                &odd.pixels()[index..index + 4],
                &[x as u8 * 11, y as u8 * 17, (x + y) as u8 * 7, 255]
            );
        }
    }
}

#[test]
fn lossy_alpha_gray_and_icc_match_references() {
    for name in ["rgb", "lossy", "rgba", "gray16", "icc-p3"] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let data =
            std::fs::read(root.join(format!("images/jpeg2000/{name}.jp2"))).expect("JP2 fixture");
        let expected = std::fs::read(root.join(format!("reference/jpeg2000/{name}.jp2.rgba")))
            .expect("OpenJPEG reference");
        let actual = crate::decode(&data).expect("JPEG 2000");
        assert_eq!(actual.pixels().len(), expected.len());
        for (actual, expected) in actual.pixels().iter().zip(&expected) {
            // Wavelet and sample conversion implementations can round differently.
            assert!(
                actual.abs_diff(*expected) <= 1,
                "{name}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn precincts_tile_parts_and_coding_modes_preserve_pixels() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images/jpeg2000");
    let expected: Vec<u8> = (0..96)
        .flat_map(|y| {
            (0..128).flat_map(move |x| {
                [
                    (x * 3 + y * 5) as u8,
                    (x * 3 + y * 5 + 60) as u8,
                    (x * 3 + y * 5 + 120) as u8,
                    255,
                ]
            })
        })
        .collect();
    for name in [
        "precincts-lrcp",
        "precincts-rlcp",
        "precincts-rpcl",
        "precincts-pcrl",
        "precincts-cprl",
        "mode-1",
        "mode-4",
        "mode-63",
        "parts-l",
        "parts-r",
    ] {
        let bytes = std::fs::read(root.join(format!("{name}.jp2"))).expect("OpenJPEG fixture");
        let image = crate::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((image.width(), image.height()), (128, 96), "{name}");
        assert_eq!(image.pixels(), expected, "{name}");
    }
}

#[test]
fn spatial_progression_handles_subsampled_components_with_odd_origins() {
    for bytes in [
        include_bytes!("../../tests/images/jpeg2000/subsampled-rpcl.j2k").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/subsampled-pcrl.j2k").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/subsampled-cprl.j2k").as_slice(),
    ] {
        let decoded =
            decode_codestream(bytes, &mut Budget::default()).expect("subsampled codestream");
        assert_eq!((decoded.width, decoded.height), (128, 96));
        assert_eq!(decoded.origin, (3, 5));
        assert_eq!(decoded.sampling, [(1, 1), (2, 2), (2, 2)]);
        for y in 0..96 {
            for x in 0..128 {
                assert_eq!(
                    decoded.planes[0][y * 128 + x],
                    ((x * 3 + y * 5) % 256) as f64
                );
            }
        }
        assert_eq!(decoded.planes[1].len(), 64 * 48);
        assert_eq!(decoded.planes[2].len(), 64 * 48);
        assert!(decoded.planes[1].iter().all(|&v| v == 120.0));
        assert!(decoded.planes[2].iter().all(|&v| v == 140.0));
    }
}

#[test]
fn large_single_tile_image_reuses_decoded_planes() {
    let image = crate::decode(include_bytes!("../../tests/images/jpeg2000/large-24mp.jp2"))
        .expect("24 megapixel JPEG 2000");
    assert_eq!((image.width(), image.height()), (6000, 4000));
    assert!(
        image
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [80, 120, 160, 255])
    );
}

#[test]
fn roi_progression_changes_and_packed_headers_preserve_pixels() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images/jpeg2000");
    let expected: Vec<u8> = (0..97)
        .flat_map(|y| {
            (0..129).flat_map(move |x| {
                [
                    (x * 13 + y * 7) as u8,
                    (x * 13 + y * 7 + 83) as u8,
                    (x * 13 + y * 7 + 166) as u8,
                    255,
                ]
            })
        })
        .collect();
    for name in ["roi", "poc", "poc-layers", "ppm", "ppt"] {
        let bytes = std::fs::read(root.join(format!("{name}.j2k"))).expect("OpenJPEG fixture");
        let image = crate::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((image.width(), image.height()), (129, 97), "{name}");
        assert_eq!(image.pixels(), expected, "{name}");
    }
}

#[test]
fn associated_alpha_preserves_low_intensity_samples() {
    // Red 128 and alpha 256 in 16-bit premultiplied RGBA.
    let image = crate::decode(include_bytes!(
        "../../tests/images/jpeg2000/associated16.jp2"
    ))
    .unwrap();
    assert_eq!(image.pixels(), [128, 0, 0, 1].repeat(64 * 64));
}

#[test]
fn palette_maps_index_component_to_rgb() {
    let image = crate::decode(include_bytes!("../../tests/images/jpeg2000/palette.jp2"))
        .expect("palette JPEG 2000");
    assert_eq!((image.width(), image.height()), (32, 16));
    for y in 0..16 {
        for x in 0..32 {
            let index = (x + y) % 16;
            let offset = (y * 32 + x) * 4;
            assert_eq!(
                &image.pixels()[offset..offset + 4],
                &[
                    (index * 17) as u8,
                    (255 - index * 17) as u8,
                    (index * 31) as u8,
                    255
                ]
            );
        }
    }
}

#[test]
fn palette_supports_signed_and_high_precision_entries() {
    // Two entries: signed 8-bit and unsigned 16-bit, at their extrema.
    let values = palette(
        &[0, 2, 2, 135, 15, 128, 0, 0, 127, 255, 255],
        &mut Budget::default(),
    )
    .expect("palette entries");
    assert_eq!(values.columns, 2);
    assert_eq!(values.values, [0.0, 0.0, 255.0, 255.0]);
}

#[test]
fn component_mapping_reorders_direct_channels() {
    let source = include_bytes!("../../tests/images/jpeg2000/rgb.jp2");
    let expected = crate::decode(source).expect("RGB");
    let mut bytes = source.to_vec();
    let header = source
        .windows(4)
        .position(|kind| kind == b"jp2h")
        .expect("JP2 header")
        - 4;
    let length = u32::from_be_bytes(source[header..header + 4].try_into().expect("box length"));
    let mapping = b"\0\0\0\x14cmap\0\x02\0\0\0\0\0\0\0\x01\0\0";
    bytes.splice(
        header + length as usize..header + length as usize,
        mapping.iter().copied(),
    );
    bytes[header..header + 4].copy_from_slice(&(length + mapping.len() as u32).to_be_bytes());
    let actual = crate::decode(&bytes).expect("mapped RGB");
    for (actual, expected) in actual
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.pixels().as_chunks::<4>().0)
    {
        assert_eq!(*actual, [expected[2], expected[0], expected[1], 255]);
    }
}

#[test]
fn malformed_palette_progression_and_packed_headers_fail() {
    for bytes in [
        include_bytes!("../../tests/images/jpeg2000/palette.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/poc.j2k").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/ppm.j2k").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/ppt.j2k").as_slice(),
    ] {
        for end in 0..bytes.len().min(256) {
            assert!(crate::decode(&bytes[..end]).is_err(), "truncation at {end}");
        }
    }
    let source = include_bytes!("../../tests/images/jpeg2000/palette.jp2");
    let mapping = source
        .windows(4)
        .position(|kind| kind == b"cmap")
        .expect("mapping");
    for (offset, value) in [(5, 255), (6, 2), (7, 255)] {
        let mut bytes = source.to_vec();
        bytes[mapping + offset] = value;
        assert!(crate::decode(&bytes).is_err());
    }
    let source = include_bytes!("../../tests/images/jpeg2000/poc.j2k");
    let poc = source
        .windows(2)
        .position(|marker| marker == [255, 0x5f])
        .expect("POC");
    for (offset, value) in [(4, 33), (5, 255), (8, 0), (9, 255), (10, 5)] {
        let mut bytes = source.to_vec();
        bytes[poc + offset] = value;
        assert!(crate::decode(&bytes).is_err());
    }
    let source = include_bytes!("../../tests/images/jpeg2000/ppm.j2k");
    let ppm = source
        .windows(2)
        .position(|marker| marker == [255, 0x60])
        .expect("PPM");
    let mut bytes = source.to_vec();
    bytes[ppm + 4] = 0; // Duplicate the second segment's index.
    assert!(crate::decode(&bytes).is_err());
    let source = include_bytes!("../../tests/images/jpeg2000/ppt.j2k");
    let ppt = source
        .windows(2)
        .position(|marker| marker == [255, 0x61])
        .expect("PPT");
    let mut bytes = source.to_vec();
    bytes[ppt + 4] = 0;
    assert!(crate::decode(&bytes).is_err());
}

#[test]
fn missing_duplicate_and_misnumbered_tile_parts_fail() {
    let bytes = include_bytes!("../../tests/images/jpeg2000/parts-l.jp2");
    let positions: Vec<_> = bytes
        .windows(2)
        .enumerate()
        .filter_map(|(i, marker)| (marker == [255, 0x90]).then_some(i))
        .collect();
    assert!(positions.len() > 1);
    for (at, value) in [
        (positions[0] + 10, 1),
        (positions[1] + 10, 0),
        (positions[0] + 11, 1),
    ] {
        let mut damaged = bytes.to_vec();
        damaged[at] = value;
        assert!(crate::decode(&damaged).is_err());
    }
    // Removing a tile-part while keeping a complete JP2 container must fail.
    let mut damaged = bytes.to_vec();
    let start = positions[1];
    let length =
        u32::from_be_bytes(bytes[start + 6..start + 10].try_into().expect("length")) as usize;
    damaged.drain(start..start + length);
    let jp2c = bytes
        .windows(4)
        .position(|kind| kind == b"jp2c")
        .expect("codestream");
    let size = u32::from_be_bytes(bytes[jp2c - 4..jp2c].try_into().expect("box length"));
    damaged[jp2c - 4..jp2c].copy_from_slice(&(size - length as u32).to_be_bytes());
    assert!(crate::decode(&damaged).is_err());
}

#[test]
fn extensions_signatures_and_decode_only() {
    for extension in ["J2C", "j2k", "jp2", "jpc"] {
        assert_eq!(Format::from_extension(extension), Some(Format::Jpeg2000));
    }
    assert_eq!(
        Format::from_signature(b"\xff\x4f\xff\x51"),
        Some(Format::Jpeg2000)
    );
    assert_eq!(
        Format::from_signature(b"\0\0\0\x0cjP  \r\n\x87\n"),
        Some(Format::Jpeg2000)
    );
    assert!(!Format::Jpeg2000.can_encode());
    let bitmap = crate::Bitmap::new(1, 1, alloc::vec![0; 4]).expect("bitmap");
    assert_eq!(
        crate::encode(&bitmap, Format::Jpeg2000),
        Err(crate::EncodeError::UnsupportedFormat)
    );
}

#[test]
fn malformed_and_oversized_codestreams_fail() {
    let bytes = include_bytes!("../../tests/images/jpeg2000/rgb.j2k");
    for end in 4..64 {
        assert!(crate::decode(&bytes[..end]).is_err(), "length {end}");
    }
    let mut data = bytes.to_vec();
    // SIZ: Xsiz and Ysiz follow Lsiz and Rsiz.
    data[8..12].copy_from_slice(&100_000u32.to_be_bytes());
    data[12..16].copy_from_slice(&100_000u32.to_be_bytes());
    assert!(crate::decode(&data).is_err());
    assert!(crate::decode(b"\0\0\0\x0cjP  \r\n\x87\n").is_err());
}

#[test]
fn damaged_codestreams_do_not_panic() {
    for source in [
        include_bytes!("../../tests/images/jpeg2000/rgb.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/rgba.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/odd.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/precincts-pcrl.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/mode-63.jp2").as_slice(),
        include_bytes!("../../tests/images/jpeg2000/parts-l.jp2").as_slice(),
    ] {
        for index in (0..source.len()).step_by(if source.len() > 4096 { 101 } else { 11 }) {
            let mut data = source.to_vec();
            data[index] ^= 255;
            let _ = crate::decode(&data);
        }
    }
}

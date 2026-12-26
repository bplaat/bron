/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::exif::{date, exposure_time, version};
use super::jpeg::{PIXEL_HEIGHT, PIXEL_WIDTH, SRGB, exif_ranges, segments};
use super::*;
use crate::{Bitmap, Format, Metadata, MetadataGroup, decode, encode};

// The compressed pixels of a JPEG, from its start of scan.
fn scan(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .windows(2)
        .position(|marker| marker == [0xff, 0xda])
        .expect("start of scan");
    &bytes[start..]
}

// A JPEG of distinct quadrants that survive compression.
fn jpeg() -> Vec<u8> {
    let pixels = (0..16 * 8)
        .flat_map(|index| {
            let (x, y) = (index % 16, index / 16);
            match (x < 8, y < 4) {
                (true, true) => [250, 0, 0, 255],
                (false, true) => [0, 250, 0, 255],
                (true, false) => [0, 0, 250, 255],
                (false, false) => [250, 250, 250, 255],
            }
        })
        .collect();
    encode(&Bitmap::new(16, 8, pixels).expect("bitmap"), Format::Jpeg).expect("encode")
}

fn decoded(bytes: &[u8]) -> (u32, u32, [u8; 3]) {
    let image = decode(bytes).expect("decode");
    let first = image.pixels();
    (
        image.width(),
        image.height(),
        [first[0], first[1], first[2]],
    )
}

// A little endian EXIF segment like a camera writes: a turned orientation and an EXIF
// directory with a date, size and color space, followed by a thumbnail directory.
fn camera_exif() -> Vec<u8> {
    let mut exif = b"II\x2a\0\x08\0\0\0".to_vec();
    let entry = |tag: u16, kind: u16, value: u32| {
        let mut entry = tag.to_le_bytes().to_vec();
        entry.extend_from_slice(&kind.to_le_bytes());
        entry.extend_from_slice(&1u32.to_le_bytes());
        entry.extend_from_slice(&value.to_le_bytes());
        entry
    };
    // The first directory at 8 with 2 entries ends at 38, the EXIF one follows.
    exif.extend_from_slice(&2u16.to_le_bytes());
    exif.extend(entry(ORIENTATION, SHORT, 6));
    exif.extend(entry(EXIF_DIRECTORY, LONG, 38));
    exif.extend_from_slice(&80u32.to_le_bytes());
    exif.extend_from_slice(&4u16.to_le_bytes());
    exif.extend(entry(0x9003, LONG, 1234));
    exif.extend(entry(COLOR_SPACE, SHORT, 0xffff));
    exif.extend(entry(PIXEL_WIDTH, LONG, 4000));
    exif.extend(entry(PIXEL_HEIGHT, SHORT, 3000));
    exif.extend_from_slice(&[0; 4]);
    exif.resize(96, 0);
    let mut segment = alloc::vec![0xff, 0xe1];
    segment.extend_from_slice(&((2 + 6 + exif.len()) as u16).to_be_bytes());
    segment.extend_from_slice(b"Exif\0\0");
    segment.extend(exif);
    segment
}

fn with_segment(jpeg: &[u8], segment: &[u8]) -> Vec<u8> {
    let mut file = jpeg[..2].to_vec();
    file.extend_from_slice(segment);
    file.extend_from_slice(&jpeg[2..]);
    file
}

#[test]
fn orientations_combine() {
    use Orientation::*;
    assert_eq!(Rotate90.then(Rotate90), Rotate180);
    assert_eq!(Rotate90.then(Rotate270), Normal);
    assert_eq!(FlipHorizontal.then(FlipVertical), Rotate180);
    assert_eq!(Rotate270.then(FlipVertical), Transpose);
    assert_eq!(Rotate90.then(FlipVertical), Transverse);
    for orientation in ORIENTATIONS {
        assert_eq!(
            Orientation::from_exif(orientation.exif()),
            Some(orientation)
        );
        assert_eq!(orientation.then(Normal), orientation);
    }
    assert_eq!(Orientation::from_exif(9), None);
}

#[test]
fn jpegs_turn_without_encoding_again() {
    let bytes = jpeg();
    let turned = reorient_jpeg(&bytes, Orientation::Rotate90).expect("reorient");
    assert_eq!(scan(&turned), scan(&bytes));
    let (width, height, first) = decoded(&turned);
    assert_eq!((width, height), (8, 16));
    // The bottom left blue quadrant is now at the top left.
    assert!(first[2] > 200 && first[0] < 50, "{first:?}");

    // A file with an orientation changes it in place.
    let back = reorient_jpeg(&turned, Orientation::Rotate270).expect("reorient");
    assert_eq!(back.len(), turned.len());
    let (width, height, first) = decoded(&back);
    assert_eq!((width, height), (16, 8));
    assert!(first[0] > 200 && first[2] < 50, "{first:?}");

    // Camera files keep their other metadata.
    let camera = with_segment(&bytes, &camera_exif());
    let upright = reorient_jpeg(&camera, Orientation::Rotate270).expect("reorient");
    assert_eq!(upright.len(), camera.len());
    assert_eq!(decoded(&upright).0, 16);
}

#[test]
fn exif_without_orientation_is_kept() {
    let mut segment = alloc::vec![0xff, 0xe1, 0, 16];
    segment.extend_from_slice(b"Exif\0\0II\x2a\0\x08\0\0\0");
    let without = with_segment(&jpeg(), &segment);
    assert_eq!(reorient_jpeg(&without, Orientation::Rotate270), None);
    assert_eq!(reorient_jpeg(b"not a jpeg", Orientation::Rotate270), None);
}

#[test]
fn encoded_photos_keep_their_metadata() {
    let camera = with_segment(&jpeg(), &camera_exif());
    let edited = copy_jpeg_exif(&camera, jpeg(), 16, 8);
    let segments = segments(&edited).expect("jpeg");
    let range = exif_ranges(&edited, &segments).remove(0);
    let exif = ExifData::new(&edited[range]).expect("exif");
    let directory = exif.first_directory().expect("directory");
    assert_eq!(exif.get(directory, ORIENTATION), Some(1));
    assert_eq!(exif.read(directory + 2 + 2 * 12, 4), Some(0));
    let exif_directory = exif.get(directory, EXIF_DIRECTORY).expect("exif directory") as usize;
    assert_eq!(exif.get(exif_directory, 0x9003), Some(1234));
    assert_eq!(exif.get(exif_directory, PIXEL_WIDTH), Some(16));
    assert_eq!(exif.get(exif_directory, PIXEL_HEIGHT), Some(8));
    assert_eq!(exif.get(exif_directory, COLOR_SPACE), Some(SRGB));
    // The pixels show upright and unchanged.
    assert_eq!(decoded(&edited).0, 16);
    assert_eq!(scan(&edited), scan(&jpeg()));
    // Files without EXIF stay as they are.
    assert_eq!(copy_jpeg_exif(&jpeg(), jpeg(), 16, 8), jpeg());
}

fn entry(tag: u16, kind: u16, count: u32, value: [u8; 4]) -> Vec<u8> {
    let mut entry = tag.to_be_bytes().to_vec();
    entry.extend_from_slice(&kind.to_be_bytes());
    entry.extend_from_slice(&count.to_be_bytes());
    entry.extend_from_slice(&value);
    entry
}

fn find<'a>(metadata: &'a [Metadata], name: &str) -> Option<&'a str> {
    metadata
        .iter()
        .find(|entry| entry.name() == name)
        .map(Metadata::value)
}

#[test]
fn exif_tags_are_named_and_formatted() {
    // A big endian directory at 8, with values after its 4 entries at 62.
    let mut data = b"MM\0\x2a\0\0\0\x08\0\x04".to_vec();
    data.extend(entry(0x010f, ASCII, 4, *b"Acme"));
    data.extend(entry(0x0112, 3, 1, [0, 6, 0, 0]));
    data.extend(entry(0x829a, 5, 1, [0, 0, 0, 62]));
    data.extend(entry(0xbeef, 3, 1, [0, 7, 0, 0]));
    data.extend_from_slice(&[0, 0, 0, 0]);
    data.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 250]);
    let mut metadata = Vec::new();
    list_exif(&data, &mut metadata);
    assert_eq!(find(&metadata, "Camera Make"), Some("Acme"));
    assert_eq!(find(&metadata, "Orientation"), Some("Rotated 90\u{b0}"));
    assert_eq!(find(&metadata, "Exposure Time"), Some("1/250 s"));
    assert_eq!(find(&metadata, "Tag 0xBEEF"), Some("7"));
    assert!(
        metadata
            .iter()
            .all(|entry| entry.group() == MetadataGroup::Exif)
    );
}

#[test]
fn gps_coordinates_and_altitude_have_their_references() {
    // An EXIF directory at 8 points to a GPS directory at 26, with values from 80.
    let mut data = b"MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    data.extend(entry(0x8825, 4, 1, [0, 0, 0, 26]));
    data.extend_from_slice(&[0, 0, 0, 0, 0, 0x04]);
    data.extend(entry(0x01, ASCII, 2, *b"S\0\0\0"));
    data.extend(entry(0x02, 5, 3, [0, 0, 0, 80]));
    data.extend(entry(0x05, 1, 1, [1, 0, 0, 0]));
    data.extend(entry(0x06, 5, 1, [0, 0, 0, 104]));
    data.extend_from_slice(&[0; 4]);
    for (numerator, denominator) in [(52, 1), (30, 1), (36, 1), (25, 2)] {
        data.extend_from_slice(&u32::to_be_bytes(numerator));
        data.extend_from_slice(&u32::to_be_bytes(denominator));
    }
    let mut metadata = Vec::new();
    list_exif(&data, &mut metadata);
    assert_eq!(find(&metadata, "Latitude"), Some("52.51\u{b0} S"));
    assert_eq!(find(&metadata, "Altitude"), Some("-12.5 m"));
    assert_eq!(metadata.len(), 2);
    assert!(
        metadata
            .iter()
            .all(|entry| entry.group() == MetadataGroup::Gps)
    );
}

#[test]
fn directories_pointing_at_each_other_are_listed_once() {
    // The first directory at 8 and the EXIF directory at 26 point at each other.
    let mut data = b"MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    data.extend(entry(EXIF_DIRECTORY, 4, 1, [0, 0, 0, 26]));
    data.extend_from_slice(&[0, 0, 0, 0, 0, 0x02]);
    data.extend(entry(EXIF_DIRECTORY, 4, 1, [0, 0, 0, 8]));
    data.extend(entry(0x8827, 3, 1, [0, 100, 0, 0]));
    data.extend_from_slice(&[0; 4]);
    let mut metadata = Vec::new();
    list_exif(&data, &mut metadata);
    assert_eq!(metadata.len(), 1);
    assert_eq!(find(&metadata, "ISO"), Some("100"));
}

#[test]
fn xmp_properties_are_listed_with_lists_joined() {
    let packet = br#"<?xpacket begin=""?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF>
        <rdf:Description rdf:about="" xmp:CreatorTool="Tool &amp; Co">
        <dc:subject><rdf:Bag><rdf:li>sea</rdf:li><rdf:li>sun</rdf:li></rdf:Bag></dc:subject>
        </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let mut metadata = Vec::new();
    list_xmp(packet, &mut metadata);
    assert_eq!(find(&metadata, "Creator Tool"), Some("Tool & Co"));
    assert_eq!(find(&metadata, "Subject"), Some("sea, sun"));
    assert_eq!(metadata.len(), 2);
}

#[test]
fn numbers_keep_only_needed_decimals() {
    assert_eq!(decimal(2.80, 1), "2.8");
    assert_eq!(decimal(50.0, 1), "50");
    assert_eq!(exposure_time(0.004), "1/250 s");
    assert_eq!(exposure_time(2.0), "2 s");
    assert_eq!(version(b"0232").as_deref(), Some("2.32"));
    assert_eq!(date("2003:05:16 06:51:43"), "2003-05-16 06:51:43");
}

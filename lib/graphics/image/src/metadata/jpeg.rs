/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;
use core::ops::Range;

use super::{COLOR_SPACE, EXIF_DIRECTORY, ExifData, ORIENTATION, Orientation};

pub(super) const PIXEL_WIDTH: u16 = 0xa002;
pub(super) const PIXEL_HEIGHT: u16 = 0xa003;
pub(super) const SRGB: u32 = 1;

pub(super) struct Segment {
    marker: u8,
    contents: Range<usize>,
}

// The segments before the pixel data, or `None` for a file that is not a JPEG.
pub(super) fn segments(jpeg: &[u8]) -> Option<Vec<Segment>> {
    if !jpeg.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut segments = Vec::new();
    let mut position = 2;
    while let Some(&[0xff, marker, high, low]) = jpeg.get(position..position + 4) {
        // Pixel data follows the start of scan, without metadata segments.
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        let end = position + 2 + usize::from(u16::from_be_bytes([high, low]));
        jpeg.get(position + 4..end)?;
        segments.push(Segment {
            marker,
            contents: position + 4..end,
        });
        position = end;
    }
    Some(segments)
}

// The EXIF data of the segments that have it.
pub(super) fn exif_ranges(jpeg: &[u8], segments: &[Segment]) -> Vec<Range<usize>> {
    segments
        .iter()
        .filter(|segment| {
            segment.marker == 0xe1 && jpeg[segment.contents.clone()].starts_with(b"Exif\0\0")
        })
        .map(|segment| segment.contents.start + 6..segment.contents.end)
        .collect()
}

// Where a new EXIF segment goes: after the JFIF segment, which has to come first.
fn exif_position(jpeg: &[u8], segments: &[Segment]) -> usize {
    segments
        .iter()
        .find(|segment| {
            segment.marker == 0xe0 && jpeg[segment.contents.clone()].starts_with(b"JFIF\0")
        })
        .map_or(2, |segment| segment.contents.end)
}

// Writes a number in a byte order.
fn write(data: &mut [u8], at: usize, length: usize, value: u32, little: bool) {
    if let Some(bytes) = data.get_mut(at..at + length) {
        for (index, byte) in bytes.iter_mut().enumerate() {
            let shift = if little { index } else { length - 1 - index } * 8;
            *byte = (value >> shift) as u8;
        }
    }
}

// Changes a number entry of a directory that EXIF data has.
fn set(data: &mut [u8], directory: usize, tag: u16, value: u32) {
    let Some(exif) = ExifData::new(data) else {
        return;
    };
    let little = exif.little;
    if let Some((at, length)) = exif.number(directory, tag) {
        write(data, at, length, value, little);
    }
}

// A big endian EXIF segment with only an orientation.
fn orientation_segment(orientation: Orientation) -> Vec<u8> {
    let mut exif = b"MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    exif.extend_from_slice(&ORIENTATION.to_be_bytes());
    exif.extend_from_slice(&[0, 3, 0, 0, 0, 1]);
    exif.extend_from_slice(&orientation.exif().to_be_bytes());
    exif.extend_from_slice(&[0; 6]);
    let mut segment = alloc::vec![0xff, 0xe1];
    segment.extend_from_slice(&((2 + 6 + exif.len()) as u16).to_be_bytes());
    segment.extend_from_slice(b"Exif\0\0");
    segment.extend(exif);
    segment
}

/// Returns a JPEG file shown with an extra orientation, by changing its EXIF orientation
/// instead of encoding its pixels again, which keeps their quality. Returns `None` for files
/// that are not JPEG, or have EXIF without an orientation, which cannot be added in place.
pub fn reorient_jpeg(jpeg: &[u8], change: Orientation) -> Option<Vec<u8>> {
    let segments = segments(jpeg)?;
    let ranges = exif_ranges(jpeg, &segments);
    // The orientations, of which the decoder shows the last one.
    let tagged: Vec<(Range<usize>, usize, u32)> = ranges
        .iter()
        .filter_map(|range| {
            let exif = ExifData::new(&jpeg[range.clone()])?;
            let directory = exif.first_directory()?;
            Some((range.clone(), directory, exif.get(directory, ORIENTATION)?))
        })
        .collect();
    let mut output = jpeg.to_vec();
    let Some((_, _, current)) = tagged.last() else {
        if !ranges.is_empty() {
            return None;
        }
        let at = exif_position(jpeg, &segments);
        output.splice(at..at, orientation_segment(change));
        return Some(output);
    };
    let current = Orientation::from_exif(*current as u16).unwrap_or_default();
    let value = u32::from(current.then(change).exif());
    for (range, directory, _) in tagged {
        set(&mut output[range], directory, ORIENTATION, value);
    }
    Some(output)
}

/// Adds the EXIF metadata of a JPEG file, like its capture date, camera and location, to a
/// JPEG of its pixels encoded again with a size. The decoder turns pixels and converts them to
/// sRGB, so the orientation and color space are reset, the size follows the new pixels, and
/// the thumbnail of the original is left out.
pub fn copy_jpeg_exif(source: &[u8], jpeg: Vec<u8>, width: u32, height: u32) -> Vec<u8> {
    let (Some(source_segments), Some(segments)) = (segments(source), segments(&jpeg)) else {
        return jpeg;
    };
    let Some(range) = exif_ranges(source, &source_segments).into_iter().next() else {
        return jpeg;
    };
    // The whole segment with its marker, length and EXIF signature.
    let mut segment = source[range.start - 10..range.end].to_vec();
    let data = &mut segment[10..];
    let Some((directory, little, exif_directory)) = ExifData::new(data).and_then(|exif| {
        let directory = exif.first_directory()?;
        Some((directory, exif.little, exif.get(directory, EXIF_DIRECTORY)))
    }) else {
        return jpeg;
    };
    set(data, directory, ORIENTATION, 1);
    // Unlinking the next directory drops the thumbnail, which shows the original.
    if let Some(count) = ExifData::new(data).and_then(|exif| exif.read(directory, 2)) {
        write(data, directory + 2 + count as usize * 12, 4, 0, little);
    }
    if let Some(exif_directory) = exif_directory {
        let exif_directory = exif_directory as usize;
        set(data, exif_directory, PIXEL_WIDTH, width);
        set(data, exif_directory, PIXEL_HEIGHT, height);
        set(data, exif_directory, COLOR_SPACE, SRGB);
    }
    let at = exif_position(&jpeg, &segments);
    let mut output = jpeg;
    output.splice(at..at, segment);
    output
}

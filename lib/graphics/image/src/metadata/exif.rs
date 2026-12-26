/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::icc::list_icc;
use super::xmp::list_xmp;
use super::{ASCII, EXIF_DIRECTORY, ExifData};
use crate::math::pow;
use crate::{Metadata, MetadataGroup};

// MARK: EXIF and TIFF tags

const GPS_DIRECTORY: u16 = 0x8825;
const XMP: u16 = 0x2bc;
const ICC_PROFILE: u16 = 0x8773;

// The size of a value of each TIFF type, by type number.
const TYPE_SIZES: [usize; 13] = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8];
// Values of more numbers than this are only counted.
const MAX_NUMBERS: usize = 16;

// A tag entry of a directory.
struct Entry<'a> {
    tag: u16,
    kind: u16,
    count: usize,
    bytes: &'a [u8],
}

impl ExifData<'_> {
    // The entries of a directory with their values.
    fn entries(&self, directory: usize) -> Vec<Entry<'_>> {
        let count = self.read(directory, 2).unwrap_or(0) as usize;
        (0..count)
            .filter_map(|index| {
                let at = directory.checked_add(2 + index * 12)?;
                let tag = self.read(at, 2)? as u16;
                let kind = self.read(at + 2, 2)? as u16;
                let count = self.read(at + 4, 4)? as usize;
                let length = TYPE_SIZES.get(usize::from(kind))?.checked_mul(count)?;
                let start = if length <= 4 {
                    at + 8
                } else {
                    self.read(at + 8, 4)? as usize
                };
                let bytes = self.data.get(start..start.checked_add(length)?)?;
                Some(Entry {
                    tag,
                    kind,
                    count,
                    bytes,
                })
            })
            .collect()
    }

    // The value of a directory pointer entry.
    fn pointer(&self, entry: &Entry<'_>) -> Option<usize> {
        self.integer(entry, 0).map(|offset| offset as usize)
    }

    // The integer at an index of a value.
    fn integer(&self, entry: &Entry<'_>, index: usize) -> Option<i64> {
        let size = TYPE_SIZES[usize::from(entry.kind)];
        let bytes = entry.bytes.get(index * size..(index + 1) * size)?;
        let value = ExifData {
            data: bytes,
            little: self.little,
        }
        .read(0, size.min(4))?;
        Some(match entry.kind {
            1 | 3 | 4 | 7 => i64::from(value),
            6 => i64::from(value as u8 as i8),
            8 => i64::from(value as u16 as i16),
            9 => i64::from(value as i32),
            _ => return None,
        })
    }

    // The rational or float at an index of a value.
    fn real(&self, entry: &Entry<'_>, index: usize) -> Option<f64> {
        let read = |at: usize, length: usize| {
            ExifData {
                data: entry.bytes,
                little: self.little,
            }
            .read(at, length)
        };
        Some(match entry.kind {
            5 | 10 => {
                let (numerator, denominator) = (read(index * 8, 4)?, read(index * 8 + 4, 4)?);
                if denominator == 0 {
                    return None;
                }
                if entry.kind == 5 {
                    f64::from(numerator) / f64::from(denominator)
                } else {
                    f64::from(numerator as i32) / f64::from(denominator as i32)
                }
            }
            11 => f64::from(f32::from_bits(read(index * 4, 4)?)),
            12 => {
                let (first, second) = (read(index * 8, 4)?, read(index * 8 + 4, 4)?);
                let bits = if self.little {
                    u64::from(second) << 32 | u64::from(first)
                } else {
                    u64::from(first) << 32 | u64::from(second)
                };
                f64::from_bits(bits)
            }
            _ => self.integer(entry, index)? as f64,
        })
    }

    // All numbers of a value, or `None` when it has too many to list.
    fn numbers(&self, entry: &Entry<'_>) -> Option<Vec<f64>> {
        (entry.count <= MAX_NUMBERS)
            .then(|| {
                (0..entry.count)
                    .map(|index| self.real(entry, index))
                    .collect()
            })
            .flatten()
    }
}

/// Lists the tags of the first image directory of TIFF structured data, like EXIF metadata,
/// with those of its EXIF and GPS directories. The XMP packet and ICC profile of a TIFF file
/// are described too.
pub(crate) fn list_exif(data: &[u8], metadata: &mut Vec<Metadata>) {
    let Some(exif) = ExifData::new(data) else {
        return;
    };
    let Some(directory) = exif.first_directory() else {
        return;
    };
    list_directory(&exif, directory, MetadataGroup::Exif, true, metadata);
}

// Lists the tags of a directory, and those of the EXIF and GPS directories it points to when it
// is the first one, so directories pointing at each other are not followed around.
fn list_directory(
    exif: &ExifData<'_>,
    directory: usize,
    group: MetadataGroup,
    first: bool,
    metadata: &mut Vec<Metadata>,
) {
    let entries = exif.entries(directory);
    for entry in &entries {
        let value = match (group, entry.tag) {
            (MetadataGroup::Exif, EXIF_DIRECTORY | GPS_DIRECTORY) => {
                if let Some(pointer) = exif
                    .pointer(entry)
                    .filter(|pointer| first && *pointer != directory)
                {
                    let group = if entry.tag == EXIF_DIRECTORY {
                        MetadataGroup::Exif
                    } else {
                        MetadataGroup::Gps
                    };
                    list_directory(exif, pointer, group, false, metadata);
                }
                continue;
            }
            (MetadataGroup::Exif, XMP) => {
                list_xmp(entry.bytes, metadata);
                continue;
            }
            (MetadataGroup::Exif, ICC_PROFILE) => {
                list_icc(entry.bytes, metadata);
                continue;
            }
            (MetadataGroup::Exif, tag) if SKIPPED_TAGS.contains(&tag) => continue,
            (MetadataGroup::Gps, 1 | 3 | 5) => continue,
            (MetadataGroup::Gps, _) => gps_value(exif, &entries, entry),
            _ => exif_value(exif, entry),
        };
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            continue;
        };
        let names = if group == MetadataGroup::Gps {
            GPS_NAMES
        } else {
            EXIF_NAMES
        };
        let name = names.iter().find(|(tag, _)| *tag == entry.tag).map_or_else(
            || format!("Tag 0x{:04X}", entry.tag),
            |(_, name)| (*name).to_string(),
        );
        metadata.push(Metadata::new(group, name, value));
    }
}

// Structure of the pixel data and binary blobs that are not shown.
const SKIPPED_TAGS: [u16; 14] = [
    0x0111, 0x0117, 0x0144, 0x0145, 0x015b, 0x0201, 0x0202, 0x0140, 0x0153, 0x0152, 0x83bb, 0x927c,
    0x9101, 0xa005,
];

const EXIF_NAMES: &[(u16, &str)] = &[
    (0x00fe, "Subfile Type"),
    (0x0100, "Image Width"),
    (0x0101, "Image Height"),
    (0x0102, "Bits per Sample"),
    (0x0103, "Compression"),
    (0x0106, "Photometric Interpretation"),
    (0x010a, "Fill Order"),
    (0x010d, "Document Name"),
    (0x010e, "Description"),
    (0x010f, "Camera Make"),
    (0x0110, "Camera Model"),
    (0x0112, "Orientation"),
    (0x0115, "Samples per Pixel"),
    (0x0116, "Rows per Strip"),
    (0x011a, "Horizontal Resolution"),
    (0x011b, "Vertical Resolution"),
    (0x011c, "Planar Configuration"),
    (0x0128, "Resolution Unit"),
    (0x0131, "Software"),
    (0x0132, "Date Modified"),
    (0x013b, "Artist"),
    (0x013c, "Host Computer"),
    (0x013d, "Predictor"),
    (0x0142, "Tile Width"),
    (0x0143, "Tile Length"),
    (0x0213, "YCbCr Positioning"),
    (0x8298, "Copyright"),
    (0x829a, "Exposure Time"),
    (0x829d, "F-Number"),
    (0x8822, "Exposure Program"),
    (0x8827, "ISO"),
    (0x8830, "Sensitivity Type"),
    (0x9000, "EXIF Version"),
    (0x9003, "Date Taken"),
    (0x9004, "Date Digitized"),
    (0x9010, "Time Zone"),
    (0x9011, "Time Zone Taken"),
    (0x9012, "Time Zone Digitized"),
    (0x9102, "Compressed Bits per Pixel"),
    (0x9201, "Shutter Speed"),
    (0x9202, "Aperture"),
    (0x9203, "Brightness"),
    (0x9204, "Exposure Bias"),
    (0x9205, "Max Aperture"),
    (0x9206, "Subject Distance"),
    (0x9207, "Metering Mode"),
    (0x9208, "Light Source"),
    (0x9209, "Flash"),
    (0x920a, "Focal Length"),
    (0x9214, "Subject Area"),
    (0x9286, "User Comment"),
    (0x9290, "Subsecond Time"),
    (0x9291, "Subsecond Time Taken"),
    (0x9292, "Subsecond Time Digitized"),
    (0x9c9b, "Title"),
    (0x9c9c, "Comment"),
    (0x9c9d, "Author"),
    (0x9c9e, "Keywords"),
    (0x9c9f, "Subject"),
    (0xa000, "FlashPix Version"),
    (0xa001, "Color Space"),
    (0xa002, "Pixel Width"),
    (0xa003, "Pixel Height"),
    (0xa20e, "Focal Plane Horizontal Resolution"),
    (0xa20f, "Focal Plane Vertical Resolution"),
    (0xa210, "Focal Plane Resolution Unit"),
    (0xa217, "Sensing Method"),
    (0xa300, "File Source"),
    (0xa301, "Scene Type"),
    (0xa401, "Custom Rendered"),
    (0xa402, "Exposure Mode"),
    (0xa403, "White Balance"),
    (0xa404, "Digital Zoom Ratio"),
    (0xa405, "Focal Length in 35mm Film"),
    (0xa406, "Scene Capture Type"),
    (0xa407, "Gain Control"),
    (0xa408, "Contrast"),
    (0xa409, "Saturation"),
    (0xa40a, "Sharpness"),
    (0xa40c, "Subject Distance Range"),
    (0xa420, "Image Unique ID"),
    (0xa430, "Camera Owner"),
    (0xa431, "Camera Serial Number"),
    (0xa432, "Lens Specification"),
    (0xa433, "Lens Make"),
    (0xa434, "Lens Model"),
    (0xa435, "Lens Serial Number"),
    (0xa460, "Composite Image"),
];

const GPS_NAMES: &[(u16, &str)] = &[
    (0x00, "GPS Version"),
    (0x02, "Latitude"),
    (0x04, "Longitude"),
    (0x06, "Altitude"),
    (0x07, "Time"),
    (0x08, "Satellites"),
    (0x09, "Receiver Status"),
    (0x0a, "Measure Mode"),
    (0x0b, "Precision"),
    (0x0c, "Speed Unit"),
    (0x0d, "Speed"),
    (0x0e, "Track Reference"),
    (0x0f, "Track"),
    (0x10, "Direction Reference"),
    (0x11, "Direction"),
    (0x12, "Map Datum"),
    (0x17, "Destination Bearing Reference"),
    (0x18, "Destination Bearing"),
    (0x1b, "Processing Method"),
    (0x1d, "Date"),
    (0x1e, "Differential"),
    (0x1f, "Horizontal Error"),
];

// The names of the values of tags with enumerated values.
const fn enumerated(tag: u16, value: i64) -> Option<&'static str> {
    Some(match (tag, value) {
        (0x0103, 1) => "None",
        (0x0103, 2) => "CCITT Huffman",
        (0x0103, 3) => "CCITT Group 3",
        (0x0103, 4) => "CCITT Group 4",
        (0x0103, 5) => "LZW",
        (0x0103, 6 | 7) => "JPEG",
        (0x0103, 8 | 32946) => "Deflate",
        (0x0103, 32773) => "PackBits",
        (0x0106, 0) => "White Is Zero",
        (0x0106, 1) => "Black Is Zero",
        (0x0106, 2) => "RGB",
        (0x0106, 3) => "Palette",
        (0x0106, 4) => "Transparency Mask",
        (0x0106, 5) => "CMYK",
        (0x0106, 6) => "YCbCr",
        (0x0106, 8) => "CIELab",
        (0x0112, 1) => "Normal",
        (0x0112, 2) => "Mirrored Horizontally",
        (0x0112, 3) => "Rotated 180\u{b0}",
        (0x0112, 4) => "Mirrored Vertically",
        (0x0112, 5) => "Mirrored Horizontally, Rotated 270\u{b0}",
        (0x0112, 6) => "Rotated 90\u{b0}",
        (0x0112, 7) => "Mirrored Horizontally, Rotated 90\u{b0}",
        (0x0112, 8) => "Rotated 270\u{b0}",
        (0x011c, 1) => "Chunky",
        (0x011c, 2) => "Planar",
        (0x0128 | 0xa210, 1) => "None",
        (0x0128 | 0xa210, 2) => "Inches",
        (0x0128 | 0xa210, 3) => "Centimeters",
        (0x0213, 1) => "Centered",
        (0x0213, 2) => "Co-sited",
        (0x8822, 0) => "Not Defined",
        (0x8822, 1) => "Manual",
        (0x8822, 2) => "Normal Program",
        (0x8822, 3) => "Aperture Priority",
        (0x8822, 4) => "Shutter Priority",
        (0x8822, 5) => "Creative Program",
        (0x8822, 6) => "Action Program",
        (0x8822, 7) => "Portrait Mode",
        (0x8822, 8) => "Landscape Mode",
        (0x9207, 0) => "Unknown",
        (0x9207, 1) => "Average",
        (0x9207, 2) => "Center Weighted Average",
        (0x9207, 3) => "Spot",
        (0x9207, 4) => "Multi-spot",
        (0x9207, 5) => "Pattern",
        (0x9207, 6) => "Partial",
        (0x9208, 0) => "Unknown",
        (0x9208, 1) => "Daylight",
        (0x9208, 2) => "Fluorescent",
        (0x9208, 3) => "Tungsten",
        (0x9208, 4) => "Flash",
        (0x9208, 9) => "Fine Weather",
        (0x9208, 10) => "Cloudy",
        (0x9208, 11) => "Shade",
        (0x9208, 17..=19) => "Standard Light",
        (0x9208, 20..=23) => "Daylight",
        (0x9208, 24) => "Studio Tungsten",
        (0xa001, 1) => "sRGB",
        (0xa001, 2) => "Adobe RGB",
        (0xa001, 0xffff) => "Uncalibrated",
        (0xa217, 1) => "Not Defined",
        (0xa217, 2) => "One-chip Color Area",
        (0xa217, 3) => "Two-chip Color Area",
        (0xa217, 4) => "Three-chip Color Area",
        (0xa217, 5) => "Color Sequential Area",
        (0xa217, 7) => "Trilinear",
        (0xa217, 8) => "Color Sequential Linear",
        (0x010a, 1) => "Most Significant Bit First",
        (0x010a, 2) => "Least Significant Bit First",
        (0xa300, 1) => "Film Scanner",
        (0xa300, 2) => "Reflection Print Scanner",
        (0xa300, 3) => "Digital Camera",
        (0xa301, 1) => "Directly Photographed",
        (0xa401, 0) => "Normal",
        (0xa401, 1) => "Custom",
        (0xa402, 0) => "Auto",
        (0xa402, 1) => "Manual",
        (0xa402, 2) => "Auto Bracket",
        (0xa403, 0) => "Auto",
        (0xa403, 1) => "Manual",
        (0xa406, 0) => "Standard",
        (0xa406, 1) => "Landscape",
        (0xa406, 2) => "Portrait",
        (0xa406, 3) => "Night",
        (0xa407, 0) => "None",
        (0xa407, 1) => "Low Gain Up",
        (0xa407, 2) => "High Gain Up",
        (0xa407, 3) => "Low Gain Down",
        (0xa407, 4) => "High Gain Down",
        (0xa408 | 0xa40a, 0) => "Normal",
        (0xa408, 1) => "Low",
        (0xa408, 2) => "High",
        (0xa409, 0) => "Normal",
        (0xa409, 1) => "Low",
        (0xa409, 2) => "High",
        (0xa40a, 1) => "Soft",
        (0xa40a, 2) => "Hard",
        (0xa40c, 0) => "Unknown",
        (0xa40c, 1) => "Macro",
        (0xa40c, 2) => "Close",
        (0xa40c, 3) => "Distant",
        _ => return None,
    })
}

// The readable value of an EXIF or TIFF tag.
fn exif_value(exif: &ExifData<'_>, entry: &Entry<'_>) -> Option<String> {
    let first = || exif.real(entry, 0);
    match entry.tag {
        // Windows stores these as UTF-16 bytes.
        0x9c9b..=0x9c9f => return Some(utf16(entry.bytes, true)),
        0x9000 | 0xa000 => return version(entry.bytes),
        0x9286 => return Some(user_comment(entry.bytes)),
        0x829a => return first().map(exposure_time),
        0x829d => return first().map(|value| format!("f/{}", decimal(value, 1))),
        0x9201 => return first().map(|value| exposure_time(pow(2.0, -value))),
        0x9202 | 0x9205 => {
            return first().map(|value| format!("f/{}", decimal(pow(2.0, value / 2.0), 1)));
        }
        0x9204 => {
            return first().map(|value| match decimal(value, 1).as_str() {
                "0" | "-0" => String::from("0 EV"),
                bias if value > 0.0 => format!("+{bias} EV"),
                bias => format!("{bias} EV"),
            });
        }
        // EXIF dates separate their parts with colons, like 2003:05:16 06:51:43.
        0x0132 | 0x9003 | 0x9004 => return Some(date(&text(entry.bytes))),
        0x920a => return first().map(|value| format!("{} mm", decimal(value, 1))),
        0xa405 => return first().map(|value| format!("{} mm", decimal(value, 0))),
        0x9206 => return first().map(|value| format!("{} m", decimal(value, 2))),
        0x9209 => {
            let flash = exif.integer(entry, 0)?;
            return Some(String::from(if flash & 1 != 0 {
                "Fired"
            } else {
                "Did Not Fire"
            }));
        }
        0xa432 => {
            let [short, long, short_f, long_f] =
                core::array::from_fn(|index| exif.real(entry, index));
            let focal = match (short?, long?) {
                (short, long) if short == long => format!("{} mm", decimal(short, 0)),
                (short, long) => format!("{}\u{2013}{} mm", decimal(short, 0), decimal(long, 0)),
            };
            return Some(match (short_f, long_f) {
                (Some(short), Some(long)) if short == long => {
                    format!("{focal} f/{}", decimal(short, 1))
                }
                (Some(short), Some(long)) => {
                    format!(
                        "{focal} f/{}\u{2013}{}",
                        decimal(short, 1),
                        decimal(long, 1)
                    )
                }
                _ => focal,
            });
        }
        _ => {}
    }
    if entry.count == 1
        && let Some(name) = exif
            .integer(entry, 0)
            .and_then(|value| enumerated(entry.tag, value))
    {
        return Some(String::from(name));
    }
    generic_value(exif, entry)
}

// The readable value of a GPS tag, with its reference for a coordinate or altitude.
fn gps_value(exif: &ExifData<'_>, entries: &[Entry<'_>], entry: &Entry<'_>) -> Option<String> {
    let reference = |tag: u16| {
        entries
            .iter()
            .find(|entry| entry.tag == tag)
            .map(|entry| text(entry.bytes))
    };
    let real = |index| exif.real(entry, index);
    match entry.tag {
        0x00 => Some(
            entry
                .bytes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("."),
        ),
        0x02 | 0x04 => {
            let degrees =
                real(0)? + real(1).unwrap_or(0.0) / 60.0 + real(2).unwrap_or(0.0) / 3600.0;
            let reference = reference(entry.tag - 1).unwrap_or_default();
            Some(
                format!("{}\u{b0} {reference}", decimal(degrees, 6))
                    .trim_end()
                    .into(),
            )
        }
        0x06 => {
            let below = entries
                .iter()
                .find(|entry| entry.tag == 0x05)
                .and_then(|reference| exif.integer(reference, 0))
                == Some(1);
            Some(format!(
                "{}{} m",
                if below { "-" } else { "" },
                decimal(real(0)?, 1)
            ))
        }
        0x1d => Some(date(&text(entry.bytes))),
        0x07 => {
            let [hours, minutes, seconds] = [real(0)?, real(1)?, real(2)?];
            Some(format!(
                "{:02}:{:02}:{:02} UTC",
                hours as u32, minutes as u32, seconds as u32
            ))
        }
        _ => generic_value(exif, entry),
    }
}

// The value of a tag as text or numbers.
fn generic_value(exif: &ExifData<'_>, entry: &Entry<'_>) -> Option<String> {
    match entry.kind {
        ASCII => Some(text(entry.bytes)),
        1 | 7 if is_text(entry.bytes) => Some(text(entry.bytes)),
        1 | 7 if entry.count > MAX_NUMBERS => Some(bytes(entry.count)),
        _ => match exif.numbers(entry) {
            Some(numbers) => Some(
                numbers
                    .iter()
                    .map(|number| decimal(*number, 4))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            None => Some(format!("{} values", entry.count)),
        },
    }
}

// An exposure time as a fraction of a second, or in seconds.
pub(super) fn exposure_time(seconds: f64) -> String {
    if seconds > 0.0 && seconds < 1.0 {
        format!("1/{} s", decimal(1.0 / seconds, 0))
    } else {
        format!("{} s", decimal(seconds, 1))
    }
}

// An EXIF date with dashes between the parts of its date.
pub(super) fn date(date: &str) -> String {
    match date.split_at_checked(10) {
        Some((day, time)) if day.as_bytes().get(4) == Some(&b':') => {
            format!("{}{time}", day.replace(':', "-"))
        }
        _ => date.into(),
    }
}

// An EXIF version of four digits, like 0232 for 2.32.
pub(super) fn version(bytes: &[u8]) -> Option<String> {
    let [major @ .., minor_1, minor_2] = bytes else {
        return None;
    };
    let major = core::str::from_utf8(major).ok()?.trim_start_matches('0');
    Some(format!(
        "{}.{}{}",
        if major.is_empty() { "0" } else { major },
        char::from(*minor_1),
        char::from(*minor_2)
    ))
}

// A user comment, after its character code.
fn user_comment(bytes: &[u8]) -> String {
    match bytes.split_at_checked(8) {
        Some((b"UNICODE\0", rest)) => utf16(rest, false),
        Some((_, rest)) => text(rest),
        None => text(bytes),
    }
}

/// The number of bytes of binary data.
fn bytes(count: usize) -> String {
    format!("{count} bytes")
}

// Whether bytes are printable text, up to its terminator.
fn is_text(bytes: &[u8]) -> bool {
    let text = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    !text.is_empty()
        && text
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
}

// Text up to its terminator, trimmed, as UTF-8 or else Latin-1.
pub(crate) fn text(bytes: &[u8]) -> String {
    let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    match core::str::from_utf8(bytes) {
        Ok(text) => text.trim().into(),
        Err(_) => bytes
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>()
            .trim()
            .into(),
    }
}

// UTF-16 text up to its terminator.
pub(super) fn utf16(bytes: &[u8], little: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|unit| {
        if little {
            u16::from_le_bytes(*unit)
        } else {
            u16::from_be_bytes(*unit)
        }
    });
    char::decode_utf16(units.take_while(|unit| *unit != 0))
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect::<String>()
        .trim()
        .into()
}

/// A number with at most some decimals, without trailing zeros.
pub(crate) fn decimal(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        text
    }
}

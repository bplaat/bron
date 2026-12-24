/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Cursor, Read, Seek};

use crate::bytes::Bytes;
use crate::picture::{Picture, PictureKind};
use crate::source::Source;
use crate::tags::{Collector, MAX_PICTURE_SIZE, MAX_TEXT_SIZE};
use crate::{Error, genre};

/// Whole tags with unsynchronisation have to be decoded in memory
const MAX_UNSYNC_SIZE: u64 = 64 * 1024 * 1024;

// MARK: ID3v2
/// Read the ID3v2 tag at an offset and return the offset after it.
pub(crate) fn read_v2<R: Read + Seek>(
    source: &mut Source<R>,
    offset: u64,
    collector: &mut Collector,
) -> Result<Option<u64>, Error> {
    if offset + 10 > source.len() {
        return Ok(None);
    }
    let [b'I', b'D', b'3', version, _, flags, size @ ..] = source.array::<10>(offset)? else {
        return Ok(None);
    };
    let Some(size) = syncsafe(size) else {
        return Ok(None);
    };
    let start = offset + 10;
    let end = (start + u64::from(size)).min(source.len());
    let unsync = flags & 0x80 != 0;
    let extended = flags & 0x40 != 0;
    let footer = if version == 4 && flags & 0x10 != 0 {
        10
    } else {
        0
    };
    match version {
        // This flag means a compression that was never defined in ID3v2.2
        2 if extended => {}
        2 | 3 if unsync => {
            if end - start <= MAX_UNSYNC_SIZE {
                let bytes = remove_unsync(&source.bytes(start, end - start)?);
                let end = bytes.len() as u64;
                let mut source = Source::new(Cursor::new(bytes))?;
                read_frames(&mut source, version, flags, 0, end, collector)?;
            }
        }
        2..=4 => read_frames(source, version, flags, start, end, collector)?,
        _ => {}
    }
    Ok(Some((end + footer).min(source.len())))
}

fn read_frames<R: Read + Seek>(
    source: &mut Source<R>,
    version: u8,
    tag_flags: u8,
    mut offset: u64,
    end: u64,
    collector: &mut Collector,
) -> Result<(), Error> {
    if version > 2 && tag_flags & 0x40 != 0 && offset + 4 <= end {
        let size = source.array::<4>(offset)?;
        // Some files set the flag without an extended header
        if !size.iter().all(u8::is_ascii_alphanumeric) {
            offset += if version == 3 {
                4 + u64::from(u32::from_be_bytes(size))
            } else {
                u64::from(syncsafe(size).unwrap_or(0))
            };
        }
    }

    let mut date = DateParts::default();
    let header_size = if version == 2 { 6 } else { 10 };
    while offset + header_size < end {
        let body = offset + header_size;
        let (id, size, flags) = if version == 2 {
            let [a, b, c, size @ ..] = source.array::<6>(offset)?;
            let size = u32::from_be_bytes([0, size[0], size[1], size[2]]);
            ([a, b, c, 0], size, 0)
        } else {
            let [a, b, c, d, s0, s1, s2, s3, flags @ ..] = source.array::<10>(offset)?;
            let size = [s0, s1, s2, s3];
            let size = if version == 3 {
                u32::from_be_bytes(size)
            } else {
                v4_frame_size(source, size, body, end)?
            };
            ([a, b, c, d], size, u16::from_be_bytes(flags))
        };
        // Tagging programs also write three letter names in newer versions
        let id = id.strip_suffix(&[0]).unwrap_or(&id);
        if !id
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            break;
        }
        let size = u64::from(size);
        if size > end - body {
            break;
        }
        offset = body + size;

        let id = str::from_utf8(id).unwrap_or_default();
        let is_picture = matches!(id, "APIC" | "PIC");
        collector.has_picture |= is_picture && size > 0;
        let max_size = if is_picture {
            MAX_PICTURE_SIZE
        } else {
            MAX_TEXT_SIZE
        };
        if is_picture != collector.wants_pictures || size > max_size || !is_known_frame(id) {
            continue;
        }
        let data = source.bytes(body, size)?;
        if let Some(data) = decode_frame(data, version, flags, tag_flags & 0x80 != 0, max_size) {
            // Damaged frames are left out
            let _ = read_frame(id, &data, &mut date, collector);
        }
    }
    date.finish(collector);
    Ok(())
}

/// Frames that are worth reading, others are binary
fn is_known_frame(id: &str) -> bool {
    id.starts_with(['T', 'W'])
        || matches!(
            id,
            "APIC"
                | "PIC"
                | "COMM"
                | "COM"
                | "USLT"
                | "ULT"
                | "UFID"
                | "UFI"
                | "IPLS"
                | "IPL"
                | "GRP1"
                | "MVNM"
                | "MVIN"
                | "RVA2"
        )
}

/// ID3v2.4 sizes are syncsafe, but old iTunes versions wrote plain numbers
fn v4_frame_size<R: Read + Seek>(
    source: &mut Source<R>,
    size: [u8; 4],
    body: u64,
    end: u64,
) -> Result<u32, Error> {
    let plain = u32::from_be_bytes(size);
    let Some(syncsafe) = syncsafe(size) else {
        return Ok(plain);
    };
    let mut fits = |size: u32| {
        let next = body + u64::from(size);
        if next + 4 > end {
            return Ok(next == end);
        }
        let id = source.array::<4>(next)?;
        Ok::<_, Error>(
            id == [0; 4]
                || id
                    .iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
        )
    };
    let use_plain = plain != syncsafe && !fits(syncsafe)? && fits(plain)?;
    Ok(if use_plain { plain } else { syncsafe })
}

/// Undo the grouping, unsynchronisation and compression of a frame.
fn decode_frame(
    mut data: Vec<u8>,
    version: u8,
    flags: u16,
    tag_unsync: bool,
    max_size: u64,
) -> Option<Vec<u8>> {
    let (compressed, encrypted, grouped, unsync, has_length) = if version == 4 {
        (
            flags & 0x08 != 0,
            flags & 0x04 != 0,
            flags & 0x40 != 0,
            flags & 0x02 != 0 || tag_unsync,
            flags & 0x01 != 0,
        )
    } else {
        let compressed = flags & 0x80 != 0;
        (
            compressed,
            flags & 0x40 != 0,
            flags & 0x20 != 0,
            false,
            compressed,
        )
    };
    if encrypted {
        return None;
    }
    let prefix = usize::from(grouped) + if has_length { 4 } else { 0 };
    if prefix > 0 {
        data = data.get(prefix..)?.to_vec();
    }
    if unsync {
        data = remove_unsync(&data);
    }
    if compressed {
        data = deflate::zlib_decompress(&data, max_size as usize).ok()?;
    }
    Some(data)
}

fn read_frame(
    id: &str,
    data: &[u8],
    date: &mut DateParts,
    collector: &mut Collector,
) -> Option<()> {
    let mut bytes = Bytes(data);
    match id {
        "APIC" | "PIC" => {
            let encoding = bytes.u8()?;
            let mime = if id == "PIC" {
                bytes.take(3)?
            } else {
                bytes.take_until_nul()?
            };
            let kind = PictureKind::from_id(u32::from(bytes.u8()?));
            let description = take_text(encoding, &mut bytes);
            // The data can also be a link to a picture
            if mime != b"-->" && !bytes.0.is_empty() {
                let mime = String::from_utf8_lossy(mime);
                collector
                    .pictures
                    .push(Picture::new(kind, &mime, description, bytes.0));
            }
        }
        "COMM" | "COM" | "USLT" | "ULT" => {
            let encoding = bytes.u8()?;
            bytes.take(3)?; // Language
            let text = decode_text(encoding, bytes.0);
            let (description, text) = text.split_once('\0').unwrap_or(("", &text));
            if id.starts_with('U') {
                collector.text("LYRICS", text);
            } else if description.is_empty() {
                collector.text("COMMENT", text);
            } else {
                collector.text(&format!("COMMENT:{description}"), text);
            }
        }
        "TXXX" | "TXX" => {
            let text = decode_text(bytes.u8()?, bytes.0);
            let (key, values) = text.split_once('\0')?;
            for value in values.split('\0') {
                collector.text(key, value);
            }
        }
        "WXXX" | "WXX" => {
            let description = take_text(bytes.u8()?, &mut bytes);
            let url = decode_text(0, bytes.0);
            collector.text(&format!("URL:{description}"), &url);
        }
        "UFID" | "UFI" => {
            let owner = String::from_utf8_lossy(bytes.take_until_nul()?);
            let id = str::from_utf8(bytes.0).ok()?;
            if owner == "http://musicbrainz.org" {
                collector.text("MUSICBRAINZ_TRACKID", id);
            } else if !id.contains(char::is_control) {
                collector.text(&format!("UFID:{owner}"), id);
            }
        }
        "TIPL" | "TMCL" | "IPLS" | "IPL" => {
            let text = decode_text(bytes.u8()?, bytes.0);
            let mut parts = text.split('\0');
            while let (Some(role), Some(name)) = (parts.next(), parts.next()) {
                if id == "TMCL" {
                    collector.text(&format!("PERFORMER:{role}"), name);
                } else {
                    collector.text(&role.to_uppercase(), name);
                }
            }
        }
        "RVA2" => read_volume(bytes, collector)?,
        _ if id.starts_with('W') => collector.text(id, &decode_text(0, data)),
        _ => {
            let text = decode_text(bytes.u8()?, bytes.0);
            for value in text.split('\0') {
                match id {
                    "TCON" | "TCO" => {
                        for genre in genre::parse(value) {
                            collector.text("GENRE", genre);
                        }
                    }
                    "TYER" | "TYE" => date.year = value.trim().to_string(),
                    "TDAT" | "TDA" => date.day_month = value.trim().to_string(),
                    _ => collector.text(text_key(id), value),
                }
                // Only the first value is a date
                if matches!(id, "TYER" | "TYE" | "TDAT" | "TDA") {
                    break;
                }
            }
        }
    }
    Some(())
}

/// ID3v2.4 volume adjustment with ReplayGain values
fn read_volume(mut bytes: Bytes<'_>, collector: &mut Collector) -> Option<()> {
    const MASTER_VOLUME: u8 = 1;
    let scope = match bytes.take_until_nul()?.to_ascii_lowercase().as_slice() {
        b"track" => "TRACK",
        b"album" => "ALBUM",
        _ => return None,
    };
    while let Some(channel) = bytes.u8() {
        let gain = f32::from(bytes.u16_be()?.cast_signed()) / 512.0;
        let peak_bits = bytes.u8()?;
        let peak_bytes = peak_bits.div_ceil(8);
        let peak = bytes
            .take(peak_bytes.into())?
            .iter()
            .fold(0.0, |peak, byte| peak * 256.0 + f64::from(*byte));
        if channel == MASTER_VOLUME {
            collector.text(
                &format!("REPLAYGAIN_{scope}_GAIN"),
                &format!("{gain:.2} dB"),
            );
            if peak > 0.0 {
                let peak = peak / 2f64.powi(i32::from(peak_bytes) * 8 - 1);
                collector.text(&format!("REPLAYGAIN_{scope}_PEAK"), &format!("{peak:.6}"));
            }
        }
    }
    Some(())
}

/// ID3v2.3 splits the date over frames
#[derive(Default)]
struct DateParts {
    year: String,
    day_month: String,
}

impl DateParts {
    fn finish(&self, collector: &mut Collector) {
        if self.year.is_empty() {
            return;
        }
        let is_date = self.year.len() == 4
            && self.day_month.len() == 4
            && self.day_month.bytes().all(|c| c.is_ascii_digit());
        if is_date {
            let (day, month) = self.day_month.split_at(2);
            collector.text("DATE", &format!("{}-{month}-{day}", self.year));
        } else {
            collector.text("DATE", &self.year);
        }
    }
}

/// Common names of the text frames, others keep their id
pub(crate) fn text_key(id: &str) -> &str {
    match id {
        "TIT1" | "TT1" | "GRP1" => "GROUPING",
        "TIT2" | "TT2" => "TITLE",
        "TIT3" | "TT3" => "SUBTITLE",
        "TPE1" | "TP1" => "ARTIST",
        "TPE2" | "TP2" => "ALBUMARTIST",
        "TPE3" | "TP3" => "CONDUCTOR",
        "TPE4" | "TP4" => "REMIXER",
        "TALB" | "TAL" => "ALBUM",
        "TCOM" | "TCM" => "COMPOSER",
        "TEXT" | "TXT" => "LYRICIST",
        "TRCK" | "TRK" => "TRACKNUMBER",
        "TPOS" | "TPA" => "DISCNUMBER",
        "TSST" => "DISCSUBTITLE",
        "TDRC" => "DATE",
        "TDRL" => "RELEASEDATE",
        "TDOR" | "TORY" | "TOR" => "ORIGINALDATE",
        "TCMP" | "TCP" => "COMPILATION",
        "TBPM" | "TBP" => "BPM",
        "TSRC" | "TRC" => "ISRC",
        "TCOP" | "TCR" => "COPYRIGHT",
        "TPUB" | "TPB" => "LABEL",
        "TSOT" | "TST" => "TITLESORT",
        "TSOP" | "TSP" => "ARTISTSORT",
        "TSOA" | "TSA" => "ALBUMSORT",
        "TSO2" | "TS2" => "ALBUMARTISTSORT",
        "TSOC" | "TSC" => "COMPOSERSORT",
        "TENC" | "TEN" => "ENCODEDBY",
        "TSSE" | "TSS" => "ENCODERSETTINGS",
        "TLAN" | "TLA" => "LANGUAGE",
        "TMED" | "TMT" => "MEDIA",
        "TMOO" => "MOOD",
        "TKEY" | "TKE" => "KEY",
        "MVNM" => "MOVEMENTNAME",
        "MVIN" => "MOVEMENT",
        _ => id,
    }
}

// MARK: ID3v1
/// Read the ID3v1 tag at the end of the file and return whether there is one.
pub(crate) fn read_v1<R: Read + Seek>(
    source: &mut Source<R>,
    collector: &mut Collector,
) -> Result<bool, Error> {
    let Some(offset) = source.len().checked_sub(128) else {
        return Ok(false);
    };
    let tag = source.array::<128>(offset)?;
    if !tag.starts_with(b"TAG") {
        return Ok(false);
    }
    let mut text = |key: &str, field: &[u8]| {
        let end = field
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(field.len());
        let field = &field[..end];
        // The encoding is unknown, but other text is very unlikely to be valid UTF-8
        let value =
            str::from_utf8(field).map_or_else(|_| decode_text(0, field), ToString::to_string);
        collector.text(key, &value);
    };
    text("TITLE", &tag[3..33]);
    text("ARTIST", &tag[33..63]);
    text("ALBUM", &tag[63..93]);
    text("DATE", &tag[93..97]);
    text("COMMENT", &tag[97..127]);
    if tag[125] == 0 && tag[126] != 0 {
        collector.text("TRACKNUMBER", &tag[126].to_string());
    }
    if let Some(genre) = genre::from_id(usize::from(tag[127])) {
        collector.text("GENRE", genre);
    }
    Ok(true)
}

// MARK: Encoding
/// Number with seven bits in each byte
fn syncsafe(bytes: [u8; 4]) -> Option<u32> {
    bytes.iter().all(|byte| *byte < 0x80).then(|| {
        bytes
            .iter()
            .fold(0, |size, byte| size << 7 | u32::from(*byte))
    })
}

/// Remove the zero that unsynchronisation puts after each 0xff.
fn remove_unsync(data: &[u8]) -> Vec<u8> {
    let mut previous = 0;
    data.iter()
        .copied()
        .filter(|byte| {
            let keep = previous != 0xff || *byte != 0;
            previous = *byte;
            keep
        })
        .collect()
}

/// Decode text with its NUL separators.
fn decode_text(encoding: u8, data: &[u8]) -> String {
    match encoding {
        1 | 2 => {
            let mut big_endian = encoding == 2;
            let units = data.as_chunks().0.iter().filter_map(|unit| {
                // Each value can start with its own byte order mark
                match unit {
                    [0xff, 0xfe] => big_endian = false,
                    [0xfe, 0xff] => big_endian = true,
                    _ if big_endian => return Some(u16::from_be_bytes(*unit)),
                    _ => return Some(u16::from_le_bytes(*unit)),
                }
                None
            });
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        3 => String::from_utf8_lossy(data).into_owned(),
        _ => data.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// Take the text before a NUL, or everything without one.
fn take_text(encoding: u8, bytes: &mut Bytes<'_>) -> String {
    let unit = if matches!(encoding, 1 | 2) { 2 } else { 1 };
    let len = bytes
        .0
        .chunks_exact(unit)
        .position(|unit| unit.iter().all(|byte| *byte == 0))
        .map_or(bytes.0.len(), |index| index * unit);
    let text = bytes.take(len).unwrap_or_default();
    let _ = bytes.take(unit);
    decode_text(encoding, text)
}

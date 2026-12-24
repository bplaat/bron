/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek};

use crate::Error;
use crate::picture::{Picture, PictureKind};
use crate::source::Source;
use crate::tags::{Collector, MAX_PICTURE_SIZE, MAX_TEXT_SIZE};

const FOOTER_SIZE: u64 = 32;
const MAX_KEY_SIZE: u64 = 255;

/// Read the APE tag that ends at an offset and return the offset of its start.
pub(crate) fn read<R: Read + Seek>(
    source: &mut Source<R>,
    end: u64,
    collector: &mut Collector,
) -> Result<Option<u64>, Error> {
    let Some(footer_offset) = end.checked_sub(FOOTER_SIZE) else {
        return Ok(None);
    };
    let footer = source.array::<32>(footer_offset)?;
    if !footer.starts_with(b"APETAGEX") {
        return Ok(None);
    }
    let field = |offset: usize| {
        u32::from_le_bytes([
            footer[offset],
            footer[offset + 1],
            footer[offset + 2],
            footer[offset + 3],
        ])
    };
    // The size includes the footer but not the optional header
    let Some(start) = end.checked_sub(u64::from(field(12)).max(FOOTER_SIZE)) else {
        return Ok(None);
    };
    let has_header = field(20) & 1 << 31 != 0;

    let mut offset = start;
    while offset + 8 < footer_offset {
        let [s0, s1, s2, s3, flags, ..] = source.array::<8>(offset)?;
        let size = u64::from(u32::from_le_bytes([s0, s1, s2, s3]));
        offset += 8;
        let key = source.bytes(offset, (footer_offset - offset).min(MAX_KEY_SIZE + 1))?;
        let Some(key_len) = key.iter().position(|byte| *byte == 0) else {
            break;
        };
        let key = String::from_utf8_lossy(&key[..key_len]);
        offset += key_len as u64 + 1;
        if size > footer_offset - offset {
            break;
        }
        let value_offset = offset;
        offset += size;

        let is_text = flags >> 1 & 3 != 1;
        if is_text && !collector.wants_pictures && size <= MAX_TEXT_SIZE {
            let value = source.bytes(value_offset, size)?;
            let key = if key.eq_ignore_ascii_case("year") {
                "DATE"
            } else {
                &key
            };
            for value in String::from_utf8_lossy(&value).split('\0') {
                collector.text(key, value);
            }
        } else if !is_text && key.to_ascii_lowercase().starts_with("cover art") {
            collector.has_picture |= size > 0;
            if collector.wants_pictures && size <= MAX_PICTURE_SIZE {
                let value = source.bytes(value_offset, size)?;
                // The data starts with a file name
                if let Some(name_len) = value.iter().position(|byte| *byte == 0) {
                    let kind = match key.to_ascii_lowercase().as_str() {
                        "cover art (front)" => PictureKind::FrontCover,
                        "cover art (back)" => PictureKind::BackCover,
                        _ => PictureKind::Other,
                    };
                    let data = &value[name_len + 1..];
                    collector
                        .pictures
                        .push(Picture::new(kind, "", String::new(), data));
                }
            }
        }
    }
    let header_size = if has_header { FOOTER_SIZE } else { 0 };
    Ok(Some(start.saturating_sub(header_size)))
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::string::String;
use alloc::vec::Vec;

use super::exif::{text, utf16};
use crate::{Metadata, MetadataGroup};

/// Lists the description of an ICC profile as its color profile.
pub(crate) fn list_icc(profile: &[u8], metadata: &mut Vec<Metadata>) {
    if let Some(description) = icc_description(profile) {
        metadata.push(Metadata::new(
            MetadataGroup::Image,
            "Color Profile".into(),
            description,
        ));
    }
}

// The description of an ICC profile, from its v2 text description or v4 localized description.
fn icc_description(profile: &[u8]) -> Option<String> {
    let be32 = |at: usize| {
        profile
            .get(at..at.checked_add(4)?)
            .map(|bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    };
    let count = be32(128)?;
    let tag = (0..count.min(profile.len() / 12)).find_map(|index| {
        let entry = 132 + index * 12;
        (profile.get(entry..entry + 4)? == b"desc").then_some(())?;
        let offset = be32(entry + 4)?;
        profile.get(offset..offset.checked_add(be32(entry + 8)?)?)
    })?;
    let description = match tag.get(..4)? {
        b"desc" => {
            let length = u32::from_be_bytes(tag.get(8..12)?.try_into().ok()?) as usize;
            text(tag.get(12..12 + length)?)
        }
        b"mluc" => {
            let length = u32::from_be_bytes(tag.get(20..24)?.try_into().ok()?) as usize;
            let offset = u32::from_be_bytes(tag.get(24..28)?.try_into().ok()?) as usize;
            utf16(tag.get(offset..offset.checked_add(length)?)?, false)
        }
        _ => return None,
    };
    (!description.is_empty()).then_some(description)
}

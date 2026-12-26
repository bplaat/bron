/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::string::String;
use alloc::vec::Vec;

use crate::{Metadata, MetadataGroup};

/// Lists the properties of an XMP packet: the attributes and text of its description
/// elements, with the values of lists joined.
pub(crate) fn list_xmp(packet: &[u8], metadata: &mut Vec<Metadata>) {
    let Ok(xml) = core::str::from_utf8(packet) else {
        return;
    };
    let mut elements: Vec<&str> = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        let content = rest[..start].trim();
        if !content.is_empty()
            && let Some(name) = elements.iter().rev().find(|name| !name.starts_with("rdf:"))
        {
            add_xmp(metadata, name, &unescape(content));
        }
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(index) = elements.iter().rposition(|element| *element == name.trim()) {
                elements.truncate(index);
            }
            continue;
        }
        let closed = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let (name, attributes) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        for (attribute, value) in attributes_of(attributes) {
            if !attribute.starts_with("xmlns")
                && !attribute.starts_with("rdf:")
                && !attribute.starts_with("xml:")
                && !attribute.starts_with("x:")
            {
                add_xmp(metadata, attribute, &unescape(value));
            }
        }
        if !closed {
            elements.push(name);
        }
    }
}

// The name and value pairs of the attributes of a tag.
fn attributes_of(mut attributes: &str) -> impl Iterator<Item = (&str, &str)> {
    core::iter::from_fn(move || {
        let (name, rest) = attributes.split_once('=')?;
        let rest = rest.trim_start();
        let quote = rest.chars().next()?;
        let rest = rest.get(1..)?;
        let (value, rest) = rest.split_once(quote)?;
        attributes = rest;
        Some((name.trim(), value))
    })
}

// Adds an XMP property, or a value to the property before it with the same name.
fn add_xmp(metadata: &mut Vec<Metadata>, name: &str, value: &str) {
    let name = readable_name(name);
    match metadata.last_mut() {
        Some(last) if last.group == MetadataGroup::Xmp && last.name == name => {
            last.value.push_str(", ");
            last.value.push_str(value);
        }
        _ => metadata.push(Metadata::new(MetadataGroup::Xmp, name, value.into())),
    }
}

// A property name without its namespace prefix, with words split, like Creator Tool for
// xmp:CreatorTool.
fn readable_name(name: &str) -> String {
    let name = name.rsplit(':').next().unwrap_or(name);
    let mut readable = String::new();
    let mut previous: Option<char> = None;
    for character in name.chars() {
        if character.is_ascii_uppercase()
            && previous.is_some_and(|previous| previous.is_ascii_lowercase())
        {
            readable.push(' ');
        }
        readable.push(if previous.is_none() {
            character.to_ascii_uppercase()
        } else {
            character
        });
        previous = Some(character);
    }
    readable
}

// Text with its XML character references resolved.
fn unescape(text: &str) -> String {
    let mut unescaped = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        unescaped.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find(';') else {
            break;
        };
        let reference = &rest[1..end];
        let character = match reference {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => reference
                .strip_prefix("#x")
                .map_or_else(
                    || reference.strip_prefix('#').and_then(|n| n.parse().ok()),
                    |hex| u32::from_str_radix(hex, 16).ok(),
                )
                .and_then(char::from_u32),
        };
        match character {
            Some(character) => {
                unescaped.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                unescaped.push('&');
                rest = &rest[1..];
            }
        }
    }
    unescaped.push_str(rest);
    unescaped
}

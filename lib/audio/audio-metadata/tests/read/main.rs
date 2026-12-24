/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Reads small music files that are built in code.

use std::io::Cursor;

use audio_metadata::{Error, Metadata, Picture};

mod fixtures;
mod mp3;
mod mp4;
mod ogg;
mod robustness;
mod webm;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

fn read(data: &[u8]) -> Metadata {
    audio_metadata::read_from(Cursor::new(data)).expect("valid file")
}

fn read_error(data: &[u8]) -> Error {
    audio_metadata::read_from(Cursor::new(data)).expect_err("invalid file")
}

fn read_pictures(data: &[u8]) -> Vec<Picture> {
    audio_metadata::read_pictures_from(Cursor::new(data)).expect("valid file")
}

/// Values of an extra tag
fn extra<'a>(metadata: &'a Metadata, name: &str) -> Vec<&'a str> {
    metadata
        .extra
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .collect()
}

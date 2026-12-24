/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::io::Cursor;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = audio_metadata::read_from(Cursor::new(data));
    let _ = audio_metadata::read_pictures_from(Cursor::new(data));
});

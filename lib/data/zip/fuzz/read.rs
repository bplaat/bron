/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::io::{Cursor, Read};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return;
    };
    for index in 0..16 {
        let Ok(mut file) = archive.by_index(index) else {
            break;
        };
        let _ = file.name();
        let mut contents = Vec::new();
        let _ = file.by_ref().take(1 << 20).read_to_end(&mut contents);
    }
});

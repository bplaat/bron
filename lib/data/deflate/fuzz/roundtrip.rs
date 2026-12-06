/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use deflate::Level;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((&level, data)) = data.split_first() else {
        return;
    };
    let level = match level % 5 {
        0 => Level::Store,
        1 => Level::Fast,
        2 => Level::Default,
        3 => Level::Best,
        _ => Level::Crunch,
    };
    let compressed = deflate::compress(data, level);
    assert_eq!(
        deflate::decompress(&compressed, data.len()).as_deref(),
        Ok(data)
    );
    let compressed = deflate::zlib_compress(data, level);
    assert_eq!(
        deflate::zlib_decompress(&compressed, data.len()).as_deref(),
        Ok(data)
    );
});

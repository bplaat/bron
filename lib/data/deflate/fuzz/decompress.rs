/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use deflate::Level;

const LIMIT: usize = 1 << 20;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(out) = deflate::decompress(data, LIMIT) {
        assert!(out.len() <= LIMIT);
        let again = deflate::decompress(&deflate::compress(&out, Level::Fast), LIMIT);
        assert_eq!(again.as_deref(), Ok(&out[..]));
    }
    if let Ok(out) = deflate::zlib_decompress(data, LIMIT) {
        assert_eq!(deflate::zlib_decompress_unchecked(data, LIMIT), Ok(out));
    }
});

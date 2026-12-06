/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

const LIMIT: usize = 1 << 20;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Some(out) = gzip::decompress_with_limit(data, LIMIT) {
        assert!(out.len() <= LIMIT);
        assert_eq!(gzip::decompress(&gzip::compress(&out)), Some(out));
    }
});

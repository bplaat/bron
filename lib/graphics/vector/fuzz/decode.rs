/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = vector::decode_vector(data);
});

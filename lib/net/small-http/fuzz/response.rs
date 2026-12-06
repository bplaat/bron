/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use small_http::Response;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = Response::read_from_stream(&mut &data[..]);
});

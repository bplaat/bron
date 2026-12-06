/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use url::Url;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(url) = Url::parse(text) {
        // Serializing is stable, the output parses to the same URL
        let serialized = url.to_string();
        let reparsed = Url::parse(&serialized).expect("serialized URL parses");
        assert_eq!(reparsed.to_string(), serialized);
    }
});

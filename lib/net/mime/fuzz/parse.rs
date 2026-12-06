/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use mime::Mime;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data)
        && let Ok(mime) = text.parse::<Mime>()
    {
        let serialized = mime.to_string();
        let reparsed = serialized
            .parse::<Mime>()
            .expect("serialized MIME type parses");
        assert_eq!(reparsed.to_string(), serialized);
    }
});

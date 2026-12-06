/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use simple_useragent::UserAgentParser;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    thread_local! {
        static PARSER: UserAgentParser = UserAgentParser::new();
    }
    if let Ok(text) = std::str::from_utf8(data) {
        PARSER.with(|parser| parser.parse(text));
    }
});

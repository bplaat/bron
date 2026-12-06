/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = text.parse::<Timestamp>();
    if let Ok(date) = text.parse::<Date>() {
        assert_eq!(date.to_string().parse::<Date>().ok(), Some(date));
    }
    if let Ok(date_time) = text.parse::<DateTime>() {
        assert_eq!(
            date_time.to_string().parse::<DateTime>().ok(),
            Some(date_time)
        );
    }
});

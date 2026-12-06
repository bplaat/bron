/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use uuid::Uuid;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data)
        && let Ok(uuid) = text.parse::<Uuid>()
    {
        assert_eq!(uuid.to_string().parse::<Uuid>(), Ok(uuid));
    }
    if let Ok(uuid) = Uuid::from_slice(data) {
        assert_eq!(uuid.to_string().parse::<Uuid>(), Ok(uuid));
    }
});

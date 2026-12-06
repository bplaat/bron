/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::net::IpAddr;

use maxminddb::Reader;
use maxminddb::geoip2::City;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(reader) = Reader::from_source(data.to_vec()) else {
        return;
    };
    for ip in ["81.2.69.142", "2001:218::", "0.0.0.0", "::"] {
        let ip = ip.parse::<IpAddr>().expect("valid IP address");
        if let Ok(result) = reader.lookup(ip) {
            let _ = result.decode::<City>();
        }
    }
});

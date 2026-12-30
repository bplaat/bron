/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [maxminddb](https://crates.io/crates/maxminddb) crate.
//!
//! Reads MaxMind DB format files (`.mmdb`), including GeoIP2 and GeoLite2 databases.
//!
//! # Quick start
//!
//! ```no_run
//! use maxminddb::{Reader, geoip2};
//! use std::net::IpAddr;
//!
//! let reader = Reader::open_readfile("/path/to/GeoLite2-City.mmdb").unwrap();
//! let ip: IpAddr = "89.160.20.128".parse().unwrap();
//! let result = reader.lookup(ip).unwrap();
//! if let Some(city) = result.decode::<geoip2::City>().unwrap() {
//!     println!("Country: {:?}", city.country.iso_code);
//! }
//! ```

pub use crate::error::MaxMindDbError;
pub use crate::metadata::Metadata;
pub use crate::reader::{LookupResult, Reader};

pub mod geoip2;

mod decoder;
mod error;
mod metadata;
mod reader;

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    fn test_db_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-data/GeoLite2-City-Test.mmdb")
    }

    #[test]
    fn test_open_readfile() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        assert!(reader.metadata().node_count > 0);
        assert_eq!(reader.metadata().ip_version, 6);
        assert_eq!(reader.metadata().record_size, 28);
        assert!(reader.metadata().database_type.contains("City"));
    }

    #[test]
    fn test_lookup_known_ipv4() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        let ip: IpAddr = "89.160.20.128".parse().unwrap();
        let result = reader.lookup(ip).expect("lookup failed");
        assert!(result.has_data(), "expected data for 89.160.20.128");
        let city = result
            .decode::<geoip2::City>()
            .expect("decode failed")
            .expect("expected Some");
        assert_eq!(city.country.iso_code.as_deref(), Some("SE"));
    }

    #[test]
    fn decoded_records_outlive_the_reader_and_can_be_decoded_repeatedly() {
        let city = {
            let reader = Reader::open_readfile(test_db_path()).unwrap();
            let result = reader.lookup("89.160.20.128".parse().unwrap()).unwrap();
            let first = result.decode::<geoip2::City>().unwrap().unwrap();
            let second = result.decode::<geoip2::City>().unwrap().unwrap();
            assert_eq!(first.country.iso_code, second.country.iso_code);
            first
        };
        assert_eq!(city.country.iso_code.as_deref(), Some("SE"));
    }

    #[test]
    fn test_lookup_ipv6_and_ipv4_mapped() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        let city = |ip: &str| {
            reader
                .lookup(ip.parse().unwrap())
                .expect("lookup failed")
                .decode::<geoip2::City>()
                .expect("decode failed")
                .and_then(|city| city.country.iso_code)
        };
        assert_eq!(city("2001:218::1").as_deref(), Some("JP"));
        assert_eq!(city("::ffff:89.160.20.128"), city("89.160.20.128"));
        assert_eq!(city("2001:db8::1"), None);
    }

    #[test]
    fn test_lookup_unknown_ip() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        // 192.0.2.0/24 is reserved documentation range, not in the DB.
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let result = reader.lookup(ip).expect("lookup failed");
        assert!(!result.has_data());
        let decoded = result.decode::<geoip2::City>().expect("decode failed");
        assert!(decoded.is_none());
    }

    #[test]
    fn test_lookup_city_fields() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        let ip: IpAddr = "81.2.69.142".parse().unwrap();
        let result = reader.lookup(ip).expect("lookup failed");
        if result.has_data() {
            let city = result
                .decode::<geoip2::City>()
                .expect("decode failed")
                .expect("expected Some");
            // Verify we can access nested fields without panic
            let _ = city.city.names.english;
            let _ = city.country.iso_code;
            let _ = city.location.latitude;
            let _ = city.location.longitude;
            let _ = city.location.time_zone;
            let _ = city.continent.code;
        }
    }

    #[test]
    fn lookup_rejects_a_tree_deeper_than_the_address() {
        // An IPv4 tree of 33 nodes that each point to the next, one more than the address has bits
        let mut database = Vec::new();
        for next in 1..=33 {
            database.extend([0, 0, next, 0, 0, next]);
        }
        database.extend([0; 16]);
        database.extend(metadata::METADATA_MARKER);
        database.push(0xe7);
        for (key, value) in [
            ("node_count", [0xa1, 33].as_slice()),
            ("record_size", &[0xa1, 24]),
            ("ip_version", &[0xa1, 4]),
            ("database_type", b"\x44Test"),
            ("binary_format_major_version", &[0xa1, 2]),
            ("binary_format_minor_version", &[0xa0]),
            ("build_epoch", &[0xa1, 1]),
        ] {
            database.push(0x40 | key.len() as u8);
            database.extend(key.as_bytes());
            database.extend(value);
        }
        let reader = Reader::from_source(database).expect("failed to parse database");
        assert!(matches!(
            reader.lookup("1.2.3.4".parse().unwrap()),
            Err(MaxMindDbError::InvalidDatabase(_))
        ));
    }

    #[test]
    fn test_from_source() {
        let buf = std::fs::read(test_db_path()).expect("failed to read file");
        let reader = Reader::from_source(buf).expect("failed to parse database");
        assert!(reader.metadata().node_count > 0);
    }

    #[test]
    fn test_metadata_build_epoch() {
        let reader = Reader::open_readfile(test_db_path()).expect("failed to open database");
        // Build epoch should be a reasonable Unix timestamp (after 2010).
        assert!(reader.metadata().build_epoch > 1_262_304_000);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::ops::Range;
use std::time::{Duration, UNIX_EPOCH};

use crate::enums::{Method, Status};
use crate::request::Request;
use crate::response::Response;

impl Response {
    /// Create a response that streams a file, with support for seeking and revalidation.
    ///
    /// Answers `206 Partial Content` or `416 Range Not Satisfiable` to a `Range` header that
    /// `If-Range` allows, `304 Not Modified` to a matching `If-None-Match` or `If-Modified-Since`
    /// header, and `200 OK` with the whole file otherwise, also for multiple ranges.
    ///
    /// `etag` is the entity tag without quotes, by default it is made from the modification time and
    /// length of the file. `Last-Modified` needs the `date` feature.
    pub fn with_file(
        req: &Request,
        mut file: File,
        content_type: &str,
        etag: Option<&str>,
    ) -> io::Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        let len = metadata.len();
        let modified = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok());
        let etag = etag
            .map(|etag| format!("\"{etag}\""))
            .or_else(|| Some(format!("\"{:x}-{len:x}\"", modified?.as_nanos())));
        let last_modified = modified.and_then(http_date);

        let mut res = Self::with_header("Accept-Ranges", "bytes");
        for (name, value) in [("ETag", &etag), ("Last-Modified", &last_modified)] {
            if let Some(value) = value {
                res = res.header(name, value);
            }
        }

        let not_modified = match req.headers.get("If-None-Match") {
            Some(tags) => tags.split(',').map(str::trim).any(|tag| {
                tag == "*" || Some(tag.strip_prefix("W/").unwrap_or(tag)) == etag.as_deref()
            }),
            None => is_same(req.headers.get("If-Modified-Since"), &last_modified),
        };
        if not_modified {
            return Ok(res.status(Status::NotModified));
        }

        let if_range = req.headers.get("If-Range");
        let range = req
            .headers
            .get("Range")
            .filter(|_| {
                req.method == Method::Get
                    && (if_range.is_none()
                        || is_same(if_range, &etag)
                        || is_same(if_range, &last_modified))
            })
            .and_then(|range| parse_range(range, len));
        let range = match range {
            Some(range) if range.is_empty() => {
                return Ok(res
                    .status(Status::RangeNotSatisfiable)
                    .header("Content-Range", format!("bytes */{len}")));
            }
            Some(range) => {
                let last = range.end - 1;
                res = res.status(Status::PartialContent).header(
                    "Content-Range",
                    format!("bytes {}-{last}/{len}", range.start),
                );
                range
            }
            None => 0..len,
        };
        file.seek(SeekFrom::Start(range.start))?;
        Ok(res
            .header("Content-Type", content_type)
            .stream(file, range.end - range.start))
    }
}

/// Whether a condition header is present and equal to the current validator
fn is_same(condition: Option<&str>, validator: &Option<String>) -> bool {
    condition.is_some() && condition == validator.as_deref()
}

/// Format the time since the Unix epoch as HTTP date
#[cfg_attr(not(feature = "date"), allow(clippy::missing_const_for_fn))]
fn http_date(time: Duration) -> Option<String> {
    cfg_select! {
        feature = "date" => {
            let timestamp = jiff::Timestamp::from_second(time.as_secs().try_into().ok()?).ok()?;
            jiff::fmt::rfc2822::DateTimePrinter::new()
                .timestamp_to_rfc9110_string(&timestamp)
                .ok()
        }
        _ => {
            _ = time;
            None
        }
    }
}

/// Parse a `Range` header for a file of `len` bytes. Returns an empty range when it is not
/// satisfiable, and `None` for the whole file when it is invalid or has multiple ranges.
fn parse_range(value: &str, len: u64) -> Option<Range<u64>> {
    let (unit, range) = value.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = range.split_once('-')?;
    let parse = |number: &str| {
        number
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| number.parse::<u64>().ok())
            .flatten()
    };
    match (first.trim(), last.trim()) {
        ("", suffix) => Some(len.saturating_sub(parse(suffix)?)..len),
        (first, "") => Some(parse(first)?.min(len)..len),
        (first, last) => {
            let (first, last) = (parse(first)?, parse(last)?);
            (first <= last).then(|| first.min(len)..last.saturating_add(1).min(len))
        }
    }
}

// MARK: Tests
#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::{env, fs};

    use super::*;

    const URL: &str = "http://localhost/song.mp3";

    /// Temporary file that is removed after the test
    pub(crate) struct TestFile(pub(crate) PathBuf);

    impl TestFile {
        pub(crate) fn new(name: &str, content: &[u8]) -> Self {
            let name = format!("small-http-{name}-{}", std::process::id());
            let path = env::temp_dir().join(name);
            fs::write(&path, content).unwrap();
            Self(path)
        }

        fn respond(&self, req: &Request) -> Response {
            let file = File::open(&self.0).unwrap();
            let mut res = Response::with_file(req, file, "audio/mpeg", Some("v1")).unwrap();
            res.read_stream().unwrap();
            res
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn test_parse_range() {
        for (value, expected) in [
            ("bytes=0-3", Some(0..4)),
            ("Bytes=2-", Some(2..10)),
            ("bytes=-3", Some(7..10)),
            ("bytes=-30", Some(0..10)),
            ("bytes=8-30", Some(8..10)),
            ("bytes=9-18446744073709551615", Some(9..10)),
            ("bytes=10-", Some(10..10)),
            ("bytes=10-12", Some(10..10)),
            ("bytes=-0", Some(10..10)),
            ("bytes=0-1,4-5", None),
            ("bytes=3-2", None),
            ("bytes=-", None),
            ("bytes=+1-2", None),
            ("bytes=a-b", None),
            ("items=0-1", None),
            ("bytes", None),
        ] {
            assert_eq!(parse_range(value, 10), expected, "value: {value}");
        }
    }

    #[test]
    fn test_whole_file() {
        let file = TestFile::new("whole", b"0123456789");
        for req in [
            Request::get(URL),
            Request::get(URL).header("Range", "bytes=0-1,3-4"),
            Request::head(URL).header("Range", "bytes=0-1"),
        ] {
            let res = file.respond(&req);
            assert_eq!(res.status, Status::Ok);
            assert_eq!(res.headers.get("Accept-Ranges"), Some("bytes"));
            assert_eq!(res.headers.get("Content-Type"), Some("audio/mpeg"));
            assert_eq!(res.headers.get("ETag"), Some("\"v1\""));
            assert_eq!(
                res.headers.contains_key("Last-Modified"),
                cfg!(feature = "date")
            );
            assert_eq!(res.body, b"0123456789");
        }
    }

    #[test]
    fn test_ranges() {
        let file = TestFile::new("ranges", b"0123456789");
        let res = file.respond(&Request::get(URL).header("Range", "bytes=2-4"));
        assert_eq!(res.status, Status::PartialContent);
        assert_eq!(res.headers.get("Content-Range"), Some("bytes 2-4/10"));
        assert_eq!(res.body, b"234");

        let res = file.respond(&Request::get(URL).header("Range", "bytes=10-"));
        assert_eq!(res.status, Status::RangeNotSatisfiable);
        assert_eq!(res.headers.get("Content-Range"), Some("bytes */10"));
        assert!(res.body.is_empty());
    }

    #[test]
    fn test_if_range() {
        let file = TestFile::new("if-range", b"0123456789");
        for (if_range, expected) in [
            ("\"v1\"", Status::PartialContent),
            ("\"v2\"", Status::Ok),
            ("W/\"v1\"", Status::Ok),
            ("Thu, 01 Jan 1970 00:00:00 GMT", Status::Ok),
        ] {
            let req = Request::get(URL)
                .header("Range", "bytes=0-1")
                .header("If-Range", if_range);
            assert_eq!(file.respond(&req).status, expected, "If-Range: {if_range}");
        }
    }

    #[test]
    fn test_not_modified() {
        let file = TestFile::new("not-modified", b"0123456789");
        for (tags, expected) in [
            ("\"v1\"", Status::NotModified),
            ("\"v0\", W/\"v1\"", Status::NotModified),
            ("*", Status::NotModified),
            ("\"v2\"", Status::Ok),
        ] {
            let res = file.respond(&Request::get(URL).header("If-None-Match", tags));
            assert_eq!(res.status, expected, "If-None-Match: {tags}");
        }
    }

    #[test]
    #[cfg(feature = "date")]
    fn test_last_modified_conditions() {
        let file = TestFile::new("last-modified", b"0123456789");
        let res = file.respond(&Request::get(URL));
        let last_modified = res.headers.get("Last-Modified").unwrap();

        let req = Request::get(URL).header("If-Modified-Since", last_modified);
        assert_eq!(file.respond(&req).status, Status::NotModified);
        // If-None-Match has priority
        let req = req.header("If-None-Match", "\"v2\"");
        assert_eq!(file.respond(&req).status, Status::Ok);

        let req = Request::get(URL)
            .header("Range", "bytes=0-1")
            .header("If-Range", last_modified);
        assert_eq!(file.respond(&req).status, Status::PartialContent);
    }

    #[test]
    fn test_default_etag_changes_with_the_file() {
        let file = TestFile::new("etag", b"0123456789");
        let etag = || {
            let opened = File::open(&file.0).unwrap();
            let res = Response::with_file(&Request::get(URL), opened, "audio/mpeg", None).unwrap();
            res.headers.get("ETag").unwrap().to_string()
        };
        let before = etag();
        assert_eq!(before, etag());
        fs::write(&file.0, b"changed").unwrap();
        assert_ne!(before, etag());
    }

    #[test]
    fn test_rejects_directories() {
        if let Ok(directory) = File::open(env::temp_dir()) {
            assert!(Response::with_file(&Request::get(URL), directory, "", None).is_err());
        }
    }
}

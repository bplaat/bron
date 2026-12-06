/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! HTTP/1.1 message parsing shared by requests and responses (RFC 9112)

use std::io::{BufRead, Read};

use crate::header_map::HeaderMap;

/// What part of a message is invalid.
pub(crate) type ParseError = &'static str;

/// Headers that frame the message, which trailers must not change.
const FRAMING_HEADERS: [&str; 3] = ["Content-Length", "Transfer-Encoding", "Host"];

/// Read one CRLF terminated line of at most `MAX_HEADER_LINE` bytes, without its CRLF.
pub(crate) fn read_line(reader: &mut dyn BufRead) -> Result<String, ParseError> {
    let mut line = String::new();
    let bytes_read = reader
        .take(crate::MAX_HEADER_LINE + 1)
        .read_line(&mut line)
        .map_err(|_| "unreadable line")?;
    if bytes_read == 0 || bytes_read as u64 > crate::MAX_HEADER_LINE {
        return Err("missing or overlong line");
    }
    line.truncate(line.strip_suffix("\r\n").ok_or("line without CRLF")?.len());
    Ok(line)
}

/// Read header lines up to the empty line, rejecting `forbidden` header names.
pub(crate) fn read_headers(
    reader: &mut dyn BufRead,
    headers: &mut HeaderMap,
    forbidden: &[&str],
) -> Result<(), ParseError> {
    loop {
        let line = read_line(reader)?;
        if line.is_empty() {
            return Ok(());
        }
        if headers.len() >= crate::MAX_HEADERS {
            return Err("too many headers");
        }
        let (name, value) = line.split_once(':').ok_or("header without colon")?;
        // No whitespace before the colon or folded lines, they let parsers disagree on framing.
        if name.is_empty() || !name.bytes().all(is_token) {
            return Err("invalid header name");
        }
        let value = value.trim_matches([' ', '\t']);
        if value.contains(['\r', '\n', '\0']) {
            return Err("invalid header value");
        }
        if forbidden
            .iter()
            .any(|forbidden| name.eq_ignore_ascii_case(forbidden))
        {
            return Err("framing header in trailers");
        }
        headers.append(name.to_string(), value.to_string());
    }
}

/// Read the body framed by the chunked Transfer-Encoding or Content-Length, adding chunked
/// trailers to `headers`. Returns `None` without a body.
pub(crate) fn read_body(
    reader: &mut dyn BufRead,
    headers: &mut HeaderMap,
    limit: usize,
) -> Result<Option<Vec<u8>>, ParseError> {
    if headers.get_all("Content-Length").count() > 1
        || headers.get_all("Transfer-Encoding").count() > 1
    {
        return Err("duplicate framing header");
    }
    if let Some(transfer_encoding) = headers.get("Transfer-Encoding") {
        if headers.contains_key("Content-Length") {
            return Err("Transfer-Encoding conflicts with Content-Length");
        }
        if !transfer_encoding.eq_ignore_ascii_case("chunked") {
            return Err("unsupported Transfer-Encoding");
        }
        let mut body = Vec::new();
        loop {
            let size_line = read_line(reader)?;
            // Strip optional chunk extensions (;...)
            let size = size_line.split(';').next().unwrap_or_default().trim();
            if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("invalid chunk size");
            }
            let size = usize::from_str_radix(size, 16).map_err(|_| "invalid chunk size")?;
            if size == 0 {
                read_headers(reader, headers, &FRAMING_HEADERS)?;
                return Ok(Some(body));
            }
            if body.len().saturating_add(size) > limit {
                return Err("body too large");
            }
            let start = body.len();
            body.resize(start + size, 0);
            reader
                .read_exact(&mut body[start..])
                .map_err(|_| "truncated chunk")?;
            let mut crlf = [0; 2];
            reader
                .read_exact(&mut crlf)
                .map_err(|_| "truncated chunk")?;
            if crlf != *b"\r\n" {
                return Err("chunk without CRLF");
            }
        }
    }
    let Some(content_length) = headers.get("Content-Length") else {
        return Ok(None);
    };
    if content_length.is_empty() || !content_length.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid Content-Length");
    }
    let content_length = content_length
        .parse::<usize>()
        .map_err(|_| "invalid Content-Length")?;
    if content_length > limit {
        return Err("body too large");
    }
    if content_length == 0 {
        return Ok(None);
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body).map_err(|_| "truncated body")?;
    Ok(Some(body))
}

/// Whether a byte is a `tchar` of an HTTP token (RFC 9110 section 5.6.2).
const fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    fn body(input: &str) -> Result<Option<Vec<u8>>, ParseError> {
        let mut reader = input.as_bytes();
        let mut headers = HeaderMap::new();
        read_headers(&mut reader, &mut headers, &[])?;
        read_body(&mut reader, &mut headers, 1024)
    }

    #[test]
    fn reads_framed_bodies() {
        assert_eq!(
            body("Content-Length: 2\r\n\r\nhi"),
            Ok(Some(b"hi".to_vec()))
        );
        assert_eq!(body("Content-Length: 0\r\n\r\n"), Ok(None));
        assert_eq!(body("\r\n"), Ok(None));
        assert_eq!(
            body("Transfer-Encoding: Chunked\r\n\r\n2;ext=1\r\nhi\r\n0\r\n\r\n"),
            Ok(Some(b"hi".to_vec()))
        );
    }

    #[test]
    fn rejects_ambiguous_framing() {
        for input in [
            "Transfer-Encoding : chunked\r\n\r\n0\r\n\r\n",
            " Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "Content Length: 2\r\n\r\nhi",
            "Content-Length: +2\r\n\r\nhi",
            "Content-Length: 2, 2\r\n\r\nhi",
            "Content-Length: 2\r\nContent-Length: 2\r\n\r\nhi",
            "Transfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n+2\r\nhi\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n0x2\r\nhi\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\nHost: evil\r\n\r\n",
            "X-Value: a\rb\r\n\r\n",
            "Content-Length: 2048\r\n\r\n",
        ] {
            assert!(body(input).is_err(), "input: {input:?}");
        }
    }
}

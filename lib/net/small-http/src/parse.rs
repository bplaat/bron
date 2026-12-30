/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! HTTP/1.1 message parsing shared by requests and responses (RFC 9112)

use std::io::{self, BufRead, Read};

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

/// How the end of a body is found.
#[derive(Clone, Copy)]
enum Framing {
    Length,
    Chunked,
    Close,
}

/// Reads exactly the body of a message from a stream, so the stream can carry a next message.
pub(crate) struct BodyReader<R> {
    reader: R,
    framing: Framing,
    /// Bytes left of the body, or of the current chunk.
    remaining: u64,
    in_chunks: bool,
    /// Headers sent after a chunked body.
    trailers: HeaderMap,
}

impl<R: BufRead> BodyReader<R> {
    /// Frame the body by the chunked Transfer-Encoding or Content-Length. Returns the reader back
    /// when the message has neither.
    fn new(reader: R, headers: &HeaderMap) -> Result<Result<Self, R>, ParseError> {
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
            return Ok(Ok(Self::with_framing(reader, Framing::Chunked, 0)));
        }
        let Some(content_length) = headers.get("Content-Length") else {
            return Ok(Err(reader));
        };
        if !content_length.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("invalid Content-Length");
        }
        let content_length = content_length
            .parse()
            .map_err(|_| "invalid Content-Length")?;
        Ok(Ok(Self::with_framing(
            reader,
            Framing::Length,
            content_length,
        )))
    }

    /// Frame the body of a response, which without framing headers ends with the connection.
    pub(crate) fn for_response(
        reader: R,
        headers: &HeaderMap,
        has_body: bool,
    ) -> Result<Self, ParseError> {
        if !has_body {
            return Ok(Self::with_framing(reader, Framing::Length, 0));
        }
        Ok(Self::new(reader, headers)?
            .unwrap_or_else(|reader| Self::with_framing(reader, Framing::Close, u64::MAX)))
    }

    fn with_framing(reader: R, framing: Framing, remaining: u64) -> Self {
        Self {
            reader,
            framing,
            remaining,
            in_chunks: false,
            trailers: HeaderMap::new(),
        }
    }

    /// Length of the body, when it is known before reading it.
    pub(crate) const fn content_length(&self) -> Option<u64> {
        match self.framing {
            Framing::Length => Some(self.remaining),
            Framing::Chunked | Framing::Close => None,
        }
    }

    /// Read the size of the next chunk, or the trailers after the last chunk.
    fn next_chunk(&mut self) -> Result<(), ParseError> {
        if self.in_chunks && !read_line(&mut self.reader)?.is_empty() {
            return Err("chunk without CRLF");
        }
        self.in_chunks = true;
        let size_line = read_line(&mut self.reader)?;
        // Strip optional chunk extensions (;...)
        let size = size_line.split(';').next().unwrap_or_default().trim();
        if !size.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("invalid chunk size");
        }
        self.remaining = u64::from_str_radix(size, 16).map_err(|_| "invalid chunk size")?;
        if self.remaining == 0 {
            read_headers(&mut self.reader, &mut self.trailers, &FRAMING_HEADERS)?;
            self.framing = Framing::Length;
        }
        Ok(())
    }
}

impl<R: BufRead> Read for BodyReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 && matches!(self.framing, Framing::Chunked) {
            self.next_chunk()
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        }
        let bytes_read = self.reader.by_ref().take(self.remaining).read(buf)?;
        if bytes_read == 0
            && self.remaining > 0
            && !buf.is_empty()
            && !matches!(self.framing, Framing::Close)
        {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated body",
            ));
        }
        self.remaining -= bytes_read as u64;
        Ok(bytes_read)
    }
}

/// Read a framed body of at most `limit` bytes, adding chunked trailers to `headers`. Returns
/// `None` without a body.
pub(crate) fn read_body(
    reader: &mut dyn BufRead,
    headers: &mut HeaderMap,
    limit: usize,
) -> Result<Option<Vec<u8>>, ParseError> {
    let Ok(mut body_reader) = BodyReader::new(reader, headers)? else {
        return Ok(None);
    };
    let limit = limit as u64;
    match body_reader.content_length() {
        Some(0) => return Ok(None),
        Some(content_length) if content_length > limit => return Err("body too large"),
        _ => {}
    }
    let mut body = Vec::new();
    body_reader
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut body)
        .map_err(|_| "invalid or truncated body")?;
    if body.len() as u64 > limit {
        return Err("body too large");
    }
    for (name, value) in body_reader.trailers {
        headers.append(name, value);
    }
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
mod tests {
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
            "Content-Length:\r\n\r\nhi",
            "Content-Length: 3\r\n\r\nhi",
            "Content-Length: 2, 2\r\n\r\nhi",
            "Content-Length: 2\r\nContent-Length: 2\r\n\r\nhi",
            "Transfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n",
            "Transfer-Encoding: chunked\r\n\r\n\r\nhi\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n401\r\n",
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

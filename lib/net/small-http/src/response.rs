/*
 * Copyright (c) 2023-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use crate::enums::{Method, Status, Version};
use crate::header_map::HeaderMap;
use crate::parse::{ParseError, read_body, read_headers, read_line};
use crate::request::Request;

/// Body that is read while it is sent
struct BodyStream {
    reader: Box<dyn Read + Send>,
    len: u64,
}

// MARK: Response
/// HTTP response
#[derive(Default)]
pub struct Response {
    /// Status
    pub status: Status,
    /// Headers
    pub headers: HeaderMap,
    /// Body, unused when the response streams its body
    pub body: Vec<u8>,
    stream: Option<BodyStream>,
    pub(crate) takeover: Option<Box<dyn FnOnce(BufReader<TcpStream>) + Send + 'static>>,
}

impl Response {
    /// Create new response
    pub fn new() -> Self {
        Self::default()
    }

    /// Create new response with status
    pub fn with_status(status: Status) -> Self {
        Self {
            status,
            ..Default::default()
        }
    }

    /// Set status
    pub const fn status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    /// Create new response with header
    pub fn with_header(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self::default().header(name.into(), value.into())
    }

    /// Set header
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    /// Create new response with body
    pub fn with_body(body: impl Into<Vec<u8>>) -> Self {
        Self {
            body: body.into(),
            ..Default::default()
        }
    }

    /// Set body
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self.stream = None;
        self
    }

    /// Create new response that streams its body, see [`Self::stream`]
    pub fn with_stream(reader: impl Read + Send + 'static, len: u64) -> Self {
        Self::default().stream(reader, len)
    }

    /// Set a body of exactly `len` bytes that is read from `reader` while it is sent, instead of
    /// being held in memory. The connection is closed when the reader fails or ends early.
    pub fn stream(mut self, reader: impl Read + Send + 'static, len: u64) -> Self {
        self.body = Vec::new();
        self.stream = Some(BodyStream {
            reader: Box::new(reader),
            len,
        });
        self
    }

    /// Whether the body is streamed and not available in [`Self::body`]
    pub const fn is_streaming(&self) -> bool {
        self.stream.is_some()
    }

    /// Read a streamed body to its end into [`Self::body`], for users that need all the bytes
    pub fn read_stream(&mut self) -> io::Result<()> {
        let mut body = Vec::new();
        if self.is_streaming() {
            self.write_body(&mut body)?;
            self.body = body;
        }
        Ok(())
    }

    /// Create new response with json body
    #[cfg(feature = "json")]
    pub fn with_json(value: impl serde::Serialize) -> Self {
        Self::default().json(value)
    }

    /// Set json body
    #[cfg(feature = "json")]
    pub fn json(mut self, value: impl serde::Serialize) -> Self {
        self.headers
            .insert("Content-Type".to_string(), "application/json".to_string());
        self.body(serde_json::to_string(&value).expect("Can't serialize json"))
    }

    /// Create new response with redirect header
    pub fn with_redirect(location: impl Into<String>) -> Self {
        Self::default().redirect(location.into())
    }

    /// Set redirect header
    pub fn redirect(mut self, location: impl Into<String>) -> Self {
        self.status = Status::TemporaryRedirect;
        self.headers.insert("Location".to_string(), location.into());
        self
    }

    /// Set takeover function
    pub fn takeover(mut self, f: impl FnOnce(BufReader<TcpStream>) + Send + 'static) -> Self {
        self.takeover = Some(Box::new(f));
        self
    }

    /// Parse json out of body
    #[cfg(feature = "json")]
    pub fn into_json<T: serde::de::DeserializeOwned>(self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }

    /// Read one response from a stream.
    ///
    /// Uses a temporary buffer that may discard bytes past the response, so only use it when the
    /// connection carries nothing else. Use [`Self::read_from_buffered_stream`] otherwise.
    pub fn read_from_stream(stream: &mut dyn Read) -> Result<Self, InvalidResponseError> {
        let mut reader = BufReader::new(stream);
        Self::read_from_buffered_stream(&mut reader)
    }

    /// Read a response from a persistent buffered stream without discarding bytes read ahead for
    /// the next response or upgraded protocol message.
    pub fn read_from_buffered_stream(
        reader: &mut dyn BufRead,
    ) -> Result<Self, InvalidResponseError> {
        Self::read_from_reader(reader, Method::Get)
    }

    /// Read a response to a request with the given method, which decides whether it has a body
    pub(crate) fn read_from_reader(
        reader: &mut dyn BufRead,
        method: Method,
    ) -> Result<Self, InvalidResponseError> {
        let mut res = Self::read_head(reader)?;
        if res.has_body(method) {
            res.body =
                read_body(reader, &mut res.headers, crate::MAX_RESPONSE_BODY)?.unwrap_or_default();
        }
        Ok(res)
    }

    /// Whether a response to a request with the given method has a body, even when its headers
    /// describe one
    pub(crate) const fn has_body(&self, method: Method) -> bool {
        !matches!(method, Method::Head)
            && !matches!(self.status, Status::NoContent | Status::NotModified)
            && self.status as i32 >= 200
    }

    /// Read the status line and headers of a response
    pub(crate) fn read_head(reader: &mut dyn BufRead) -> Result<Self, InvalidResponseError> {
        // Read first line
        let mut res = {
            let line = read_line(reader)?;
            let mut parts = line.splitn(3, ' ');
            let http_version = parts.next().ok_or(InvalidResponseError)?;
            if !matches!(http_version, "HTTP/1.0" | "HTTP/1.1") {
                return Err(InvalidResponseError);
            }
            let status_code = parts
                .next()
                .ok_or(InvalidResponseError)?
                .parse::<i32>()
                .map_err(|_| InvalidResponseError)?;
            Response::default()
                .status(Status::try_from(status_code).map_err(|_| InvalidResponseError)?)
        };

        read_headers(reader, &mut res.headers, &[])?;
        Ok(res)
    }

    pub(crate) fn write_to_stream(
        &mut self,
        stream: &mut dyn Write,
        req: &Request,
        keep_alive: bool,
    ) -> io::Result<()> {
        self.finish_headers(req, keep_alive);

        let mut head = format!("{} {}\r\n", req.version, self.status).into_bytes();
        self.headers.write_to(&mut head, "\r\n");
        head.extend_from_slice(b"\r\n");
        stream.write_all(&head)?;
        // HEAD responses must not include a message body
        if req.method != Method::Head {
            self.write_body(stream)?;
        }
        Ok(())
    }

    fn write_body(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        let Some(BodyStream { reader, len }) = self.stream.take() else {
            return writer.write_all(&self.body);
        };
        let mut reader = BufReader::with_capacity(crate::STREAM_BUFFER_SIZE, reader.take(len));
        if io::copy(&mut reader, writer)? < len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "body stream ended early",
            ));
        }
        Ok(())
    }

    #[cfg(feature = "cgi")]
    pub(crate) fn write_to_cgi_stdout(&mut self, stdout: &mut dyn Write, req: &Request) {
        _ = writeln!(stdout, "Status: {}", self.status);
        self.headers.write_to(stdout, "\n");
        _ = writeln!(stdout);
        if req.method != Method::Head {
            _ = self.write_body(stdout);
        }
    }

    fn finish_headers(&mut self, req: &Request, keep_alive: bool) {
        #[cfg(feature = "date")]
        self.headers.insert(
            "Date".to_string(),
            jiff::fmt::rfc2822::DateTimePrinter::new()
                .timestamp_to_rfc9110_string(&jiff::Timestamp::now())
                .expect("the current year is printable"),
        );
        // Without a body this would have to be the length of the file that is not modified
        if self.status != Status::NotModified {
            let content_length = match &self.stream {
                Some(stream) => stream.len,
                None => self.body.len() as u64,
            };
            self.headers
                .insert("Content-Length".to_string(), content_length.to_string());
        }
        if req.version == Version::Http1_1 {
            self.headers
                .insert_connection(keep_alive && req.headers.get("Connection") != Some("close"));
        }
    }
}

// MARK: InvalidResponseError
/// Invalid response error
#[derive(Debug)]
pub struct InvalidResponseError;

impl From<ParseError> for InvalidResponseError {
    fn from(_: ParseError) -> Self {
        Self
    }
}

impl Display for InvalidResponseError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "Invalid response")
    }
}

impl Error for InvalidResponseError {}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_response() {
        let mut response_stream =
            "HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nHello, world!".as_bytes();
        let response = Response::read_from_stream(&mut response_stream).unwrap();

        assert_eq!(response.status, Status::Ok);
        assert_eq!(response.headers.get("Content-Length").unwrap(), "13");
        assert_eq!(response.body, b"Hello, world!");
    }

    #[test]
    fn test_parse_response_with_headers() {
        let mut response_stream =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nX-Custom-Header: Value\r\n\r\n"
                .as_bytes();
        let response = Response::read_from_stream(&mut response_stream).unwrap();

        assert_eq!(response.status, Status::NotFound);
        assert_eq!(response.headers.get("Content-Length").unwrap(), "0");
        assert_eq!(response.headers.get("X-Custom-Header").unwrap(), "Value");
        assert!(response.body.is_empty());
    }

    #[test]
    fn test_parse_response_preserves_repeated_set_cookie_headers() {
        let mut response_stream = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nSet-Cookie: one=1\r\nset-cookie: two=2\r\n\r\n".as_bytes();

        let response = Response::read_from_stream(&mut response_stream).unwrap();

        assert_eq!(
            response.headers.get_all("SET-COOKIE").collect::<Vec<_>>(),
            ["one=1", "two=2"]
        );
    }

    #[test]
    fn test_parse_response_invalid() {
        let mut response_stream = "INVALID RESPONSE".as_bytes();
        let result = Response::read_from_stream(&mut response_stream);

        assert!(result.is_err());
    }

    #[test]
    fn test_parse_response_rejects_ambiguous_framing() {
        for input in [
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
        ] {
            assert!(Response::read_from_stream(&mut input.as_bytes()).is_err());
        }
    }

    #[test]
    fn test_parse_response_rejects_overlong_or_unterminated_lines() {
        let overlong = format!("HTTP/1.1 200 OK\r\nX-Test: {}\r\n\r\n", "a".repeat(8192));
        assert!(Response::read_from_stream(&mut overlong.as_bytes()).is_err());
        assert!(Response::read_from_stream(&mut b"HTTP/1.1 200 OK".as_slice()).is_err());
    }

    #[test]
    fn test_parse_response_rejects_framing_headers_in_trailers() {
        let mut input =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nContent-Length: 0\r\n\r\n"
                .as_slice();
        assert!(Response::read_from_stream(&mut input).is_err());
    }

    #[test]
    fn test_write_to_stream_preserves_connection_header() {
        let request = Request::get("http://localhost/");
        let mut response =
            Response::with_status(Status::SwitchingProtocols).header("Connection", "Upgrade");
        let mut buffer = Vec::new();

        response
            .write_to_stream(&mut buffer, &request, false)
            .unwrap();

        let response = String::from_utf8(buffer).unwrap();
        assert!(response.contains("\r\nConnection: Upgrade\r\n"));
        assert!(!response.contains("\r\nConnection: close\r\n"));
    }

    #[test]
    fn test_parse_response_chunked_encoding() {
        let mut response_stream = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nBast\r\n4\r\niaan\r\n0\r\n\r\n".as_bytes();
        let response = Response::read_from_stream(&mut response_stream).unwrap();

        assert_eq!(response.status, Status::Ok);
        assert_eq!(
            response.headers.get("Transfer-Encoding").unwrap(),
            "chunked"
        );
        assert_eq!(response.body, b"Bastiaan");
    }

    #[test]
    fn test_parse_chunked_response_trailers_before_pipelined_response() {
        let input = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\nX-Checksum: valid\r\n\r\nHTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";
        let mut reader = BufReader::new(&input[..]);

        let first = Response::read_from_buffered_stream(&mut reader).unwrap();
        assert_eq!(first.body, b"test");
        assert_eq!(first.headers.get("X-Checksum"), Some("valid"));

        let second = Response::read_from_buffered_stream(&mut reader).unwrap();
        assert_eq!(second.status, Status::NoContent);
    }

    #[test]
    fn test_parse_chunked_response_rejects_invalid_chunk_terminator() {
        let mut response_stream =
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntestXX0\r\n\r\n".as_bytes();

        assert!(Response::read_from_stream(&mut response_stream).is_err());
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_parse_response_with_json() {
        let mut response_stream = "HTTP/1.1 200 OK\r\nContent-Length: 15\r\nContent-Type: application/json\r\n\r\n{\"key\":\"value\"}".as_bytes();
        let response = Response::read_from_stream(&mut response_stream).unwrap();

        assert_eq!(response.status, Status::Ok);
        assert_eq!(
            response.headers.get("Content-Type").unwrap(),
            "application/json"
        );
        assert_eq!(response.body, b"{\"key\":\"value\"}");

        let json_value: serde_json::Value = response.into_json().unwrap();
        assert_eq!(json_value["key"], "value");
    }

    #[test]
    fn test_write_response() {
        let mut response = Response::with_status(Status::Ok)
            .header("Content-Length", "13")
            .body("Hello, world!");
        let mut response_stream = Vec::new();
        let request = Request {
            version: Version::Http1_1,
            ..Default::default()
        };
        response
            .write_to_stream(&mut response_stream, &request, true)
            .unwrap();

        let response_text = String::from_utf8(response_stream).unwrap();
        assert!(response_text.contains("HTTP/1.1 200 OK"));
        assert!(response_text.contains("Content-Length: 13"));
        assert!(response_text.contains("\r\n\r\nHello, world!"));
    }

    #[test]
    fn test_write_response_with_headers() {
        let mut response = Response::with_status(Status::NotFound)
            .header("Content-Length", "0")
            .header("X-Custom-Header", "Value");
        let mut response_stream = Vec::new();
        let request = Request {
            version: Version::Http1_1,
            ..Default::default()
        };
        response
            .write_to_stream(&mut response_stream, &request, true)
            .unwrap();

        let response_text = String::from_utf8(response_stream).unwrap();
        assert!(response_text.contains("HTTP/1.1 404 Not Found"));
        assert!(response_text.contains("Content-Length: 0"));
        assert!(response_text.contains("X-Custom-Header: Value"));
        assert!(response_text.contains("\r\n\r\n"));
    }

    #[test]
    fn test_write_response_has_one_automatic_content_length() {
        let mut response = Response::with_body("test").header("content-length", "999");
        let mut response_stream = Vec::new();
        let request = Request::default();

        response
            .write_to_stream(&mut response_stream, &request, false)
            .unwrap();

        let response_text = String::from_utf8(response_stream).unwrap();
        let content_lengths = response_text
            .lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("content-length:"))
            .collect::<Vec<_>>();
        assert_eq!(content_lengths, ["Content-Length: 4"]);
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_write_response_with_json() {
        let mut response = Response::with_json(serde_json::json!({"key": "value"}));
        let mut response_stream = Vec::new();
        let request = Request {
            version: Version::Http1_1,
            ..Default::default()
        };
        response
            .write_to_stream(&mut response_stream, &request, true)
            .unwrap();

        let response_text = String::from_utf8(response_stream).unwrap();
        assert!(response_text.contains("HTTP/1.1 200 OK"));
        assert!(response_text.contains("Content-Type: application/json"));
        assert!(response_text.contains("\r\n\r\n{\"key\":\"value\"}"));
    }
}

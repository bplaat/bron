/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{self, BufReader, Read};

use crate::client::MaybeHttpsStream;
use crate::enums::Status;
use crate::header_map::HeaderMap;
use crate::parse::BodyReader;
use crate::response::Response;

// MARK: ResponseStream
/// HTTP response of [`Request::fetch_stream`](crate::Request::fetch_stream), read its body with
/// [`Read`].
///
/// Reading fails when the connection closes before the end of the body, a download can then resume
/// with a `Range` header.
pub struct ResponseStream {
    /// Status
    pub status: Status,
    /// Headers
    pub headers: HeaderMap,
    /// Length of the body, `None` when the server did not send it
    pub content_length: Option<u64>,
    body: BodyReader<BufReader<MaybeHttpsStream>>,
}

impl ResponseStream {
    pub(crate) fn new(head: Response, body: BodyReader<BufReader<MaybeHttpsStream>>) -> Self {
        Self {
            status: head.status,
            headers: head.headers,
            content_length: body.content_length(),
            body,
        }
    }
}

impl Read for ResponseStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::Request;

    /// Answer one request per response, and keep the connections open until the test is done
    fn start_server(responses: Vec<Vec<u8>>, close: bool) -> (String, mpsc::Receiver<Request>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://{}/song.mp3", listener.local_addr().unwrap());
        let (sender, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                let mut open = Vec::new();
                for response in responses {
                    let (stream, client_addr) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream);
                    let request = Request::read_from_reader(&mut reader, client_addr).unwrap();
                    sender.send(request).unwrap();
                    _ = reader.get_mut().write_all(&response);
                    if !close {
                        open.push(reader);
                    }
                }
                thread::sleep(Duration::from_secs(5));
            })
            .expect("Failed to spawn test HTTP server thread");
        (url, receiver)
    }

    fn fetch(
        response: &[u8],
        close: bool,
        timeout: Duration,
    ) -> (ResponseStream, Vec<u8>, io::Result<usize>) {
        let (url, _requests) = start_server(vec![response.to_vec()], close);
        let mut res = Request::get(url).fetch_stream(timeout).unwrap();
        let mut body = Vec::new();
        let result = res.read_to_end(&mut body);
        (res, body, result)
    }

    #[test]
    fn test_streams_framed_bodies() {
        let timeout = Duration::from_secs(5);
        let (res, body, result) = fetch(
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ntest!",
            false,
            timeout,
        );
        assert_eq!(result.unwrap(), 4);
        assert_eq!(res.content_length, Some(4));
        assert_eq!(body, b"test");

        let (res, body, result) = fetch(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nBast\r\n4;a=b\r\niaan\r\n0\r\nX-Sum: 1\r\n\r\n",
            false,
            timeout,
        );
        assert_eq!(result.unwrap(), 8);
        assert_eq!(res.content_length, None);
        assert_eq!(body, b"Bastiaan");

        // Without framing headers the body ends with the connection
        let (_, body, result) = fetch(b"HTTP/1.0 200 OK\r\n\r\ntest", true, timeout);
        assert_eq!(result.unwrap(), 4);
        assert_eq!(body, b"test");
    }

    #[test]
    fn test_reading_truncated_bodies_fails() {
        for response in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\ntest"[..],
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\ntest",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n",
        ] {
            let (_, body, result) = fetch(response, true, Duration::from_secs(5));
            assert!(result.is_err());
            assert_eq!(body, b"test");
        }
    }

    #[test]
    fn test_timeout_of_stalled_server() {
        let (_, body, result) = fetch(
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\ntest",
            false,
            Duration::from_millis(50),
        );
        assert!(matches!(
            result.unwrap_err().kind(),
            ErrorKind::WouldBlock | ErrorKind::TimedOut
        ));
        assert_eq!(body, b"test");
    }

    #[test]
    fn test_streams_more_than_the_buffered_limit() {
        let len = crate::MAX_RESPONSE_BODY + 1;
        let mut response = format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n").into_bytes();
        response.resize(response.len() + len, 7);
        let (url, _requests) = start_server(vec![response], false);
        let mut res = Request::get(url)
            .fetch_stream(Duration::from_secs(5))
            .unwrap();
        assert_eq!(io::copy(&mut res, &mut io::sink()).unwrap(), len as u64);
    }

    #[test]
    fn test_sends_headers_and_follows_redirects() {
        let (url, requests) = start_server(
            vec![
                b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n".to_vec(),
                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\n\r\nst".to_vec(),
            ],
            false,
        );
        let mut res = Request::get(url)
            .header("Authorization", "Bearer secret")
            .header("Range", "bytes=2-")
            .fetch_stream(Duration::from_secs(5))
            .unwrap();
        assert_eq!(res.status, Status::PartialContent);
        assert_eq!(io::read_to_string(&mut res).unwrap(), "st");
        for path in ["/song.mp3", "/next"] {
            let request = requests.recv().unwrap();
            assert_eq!(request.url.path(), path);
            assert_eq!(request.headers.get("Authorization"), Some("Bearer secret"));
            assert_eq!(request.headers.get("Range"), Some("bytes=2-"));
        }
    }
}

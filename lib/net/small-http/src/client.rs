/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(feature = "tls")]
use rustls::{ClientConnection, StreamOwned};
use url::Url;

use crate::header_map::HeaderMap;
use crate::request::{FetchError, Request, fetch_with_redirects};
use crate::response::Response;
use crate::{CONNECT_TIMEOUT, FALLBACK_CONNECT_TIMEOUT, IO_TIMEOUT, KEEP_ALIVE_TIMEOUT};

// MARK: MaybeHttpsStream
#[allow(clippy::large_enum_variant)]
pub(crate) enum MaybeHttpsStream {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(StreamOwned<ClientConnection, TcpStream>),
}

impl MaybeHttpsStream {
    /// Connect to the host of an HTTP(S) URL, trying each resolved address in turn. Addresses with
    /// another one to fall back to get a shorter timeout, so an unreachable IPv6 or IPv4 route
    /// doesn't hold up the other family for long.
    pub(crate) fn connect(url: &Url) -> Result<Self, FetchError> {
        let host = url
            .host()
            .ok_or_else(|| FetchError("URL has no host".to_string()))?;
        let is_https = match url.scheme() {
            "http" => false,
            "https" => true,
            scheme => return Err(FetchError(format!("Unsupported URL scheme: {scheme}"))),
        };
        let port = url.port().unwrap_or(if is_https { 443 } else { 80 });

        let mut result = Err(io::Error::other("Host has no addresses"));
        let mut addresses = (host, port).to_socket_addrs()?.peekable();
        while let Some(address) = addresses.next() {
            let timeout = if addresses.peek().is_some() {
                FALLBACK_CONNECT_TIMEOUT
            } else {
                CONNECT_TIMEOUT
            };
            result = TcpStream::connect_timeout(&address, timeout);
            if result.is_ok() {
                break;
            }
        }
        let tcp = result?;
        tcp.set_read_timeout(Some(IO_TIMEOUT))?;
        tcp.set_write_timeout(Some(IO_TIMEOUT))?;

        if is_https {
            #[cfg(feature = "tls")]
            return Ok(Self::Tls(tls_connect(host, tcp)?));
            #[cfg(not(feature = "tls"))]
            return Err(FetchError("HTTPS requires the tls feature".to_string()));
        }
        Ok(Self::Plain(tcp))
    }

    pub(crate) fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.set_read_timeout(dur),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.get_ref().set_read_timeout(dur),
        }
    }
}

impl Read for MaybeHttpsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for MaybeHttpsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.flush(),
        }
    }
}

/// Perform a TLS handshake: rustls with Graviola crypto (TLS 1.3 preferred, hybrid post-quantum
/// key exchange) and the platform's certificate verifier.
#[cfg(feature = "tls")]
fn tls_connect(
    host: &str,
    mut tcp: TcpStream,
) -> Result<StreamOwned<ClientConnection, TcpStream>, FetchError> {
    use std::sync::LazyLock;

    use rustls::ClientConfig;
    use rustls::pki_types::ServerName;
    use rustls_platform_verifier::BuilderVerifierExt;

    static CONFIG: LazyLock<Result<Arc<ClientConfig>, String>> = LazyLock::new(|| {
        Ok(Arc::new(
            ClientConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_platform_verifier()
                .map_err(|e| e.to_string())?
                .with_no_client_auth(),
        ))
    });

    let config = CONFIG.clone().map_err(FetchError)?;
    let server_name =
        ServerName::try_from(host.to_string()).map_err(|e| FetchError(e.to_string()))?;
    let mut conn =
        ClientConnection::new(config, server_name).map_err(|e| FetchError(e.to_string()))?;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp)?;
    }
    Ok(StreamOwned::new(conn, tcp))
}

// MARK: HTTP Client
/// HTTP client
#[derive(Default, Clone)]
pub struct Client {
    connection_pool: Arc<Mutex<ConnectionPool>>,
    headers: HeaderMap,
}

impl Client {
    /// Create a new HTTP client
    pub fn new() -> Self {
        Self::default()
    }

    /// Set header
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    fn apply_default_headers(&self, request: &mut Request) {
        for (name, value) in &self.headers {
            if !request.headers.contains_key(name) {
                request.headers.insert(name.clone(), value.clone());
            }
        }
    }

    /// Fetch a request, following redirects
    pub fn fetch(&mut self, mut request: Request) -> Result<Response, FetchError> {
        self.apply_default_headers(&mut request);
        fetch_with_redirects(request, |request| Ok((self.fetch_once(request)?, ())))
            .map(|(res, ())| res)
    }

    fn fetch_once(&mut self, request: &mut Request) -> Result<Response, FetchError> {
        // Build connection key
        let host = request
            .url
            .host()
            .ok_or_else(|| FetchError("URL has no host".to_string()))?;
        let is_https = request.url.scheme() == "https";
        let port = request
            .url
            .port()
            .unwrap_or(if is_https { 443 } else { 80 });
        let conn_key = format!("{}://{}", request.url.scheme(), socket_address(host, port));

        // Get or create connection
        let mut stream = self
            .connection_pool
            .lock()
            .expect("Can't lock connection pool")
            .take_connection(&conn_key, &request.url)?;
        stream
            .get_ref()
            .set_read_timeout(Some(KEEP_ALIVE_TIMEOUT))?;

        // Send request and read response
        request.write_to_stream(stream.get_mut(), true);
        let res = Response::read_from_reader(&mut stream, request.method)?;

        // Return connection, unless the server closes it
        if !res.headers.closes_connection() {
            self.connection_pool
                .lock()
                .expect("Can't lock connection pool")
                .return_connection(&conn_key, stream);
        }
        Ok(res)
    }
}

fn socket_address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

// MARK: ConnectionPool
#[derive(Default)]
struct ConnectionPool {
    connections: HashMap<String, Vec<BufReader<MaybeHttpsStream>>>,
}

impl ConnectionPool {
    fn take_connection(
        &mut self,
        key: &str,
        url: &Url,
    ) -> Result<BufReader<MaybeHttpsStream>, FetchError> {
        if let Some(conn) = self.connections.get_mut(key).and_then(Vec::pop) {
            return Ok(conn);
        }
        Ok(BufReader::new(MaybeHttpsStream::connect(url)?))
    }

    fn return_connection(&mut self, key: &str, conn: BufReader<MaybeHttpsStream>) {
        self.connections
            .entry(key.to_string())
            .or_default()
            .push(conn);
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{BufRead, Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::thread;

    use super::*;

    #[test]
    fn test_request_headers_override_client_defaults() {
        let client = Client::new().header("X-Test", "default");
        let mut request = Request::get("http://localhost/").header("x-test", "request");

        client.apply_default_headers(&mut request);

        assert_eq!(request.headers.get("X-Test"), Some("request"));
        assert_eq!(request.headers.get_all("x-test").count(), 1);
    }

    #[test]
    fn test_ipv6_connection_keys_are_unambiguous() {
        let first = format!("https://{}", socket_address("::1", 443));
        let second = format!("https://{}", socket_address("::1:443", 443));

        assert_eq!(first, "https://[::1]:443");
        assert_eq!(second, "https://[::1:443]:443");
        assert_ne!(first, second);
    }

    #[test]
    fn test_client_reconnects_after_connection_close() {
        // Start test server that closes every connection after one response
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server_addr = listener.local_addr().unwrap();
        thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                for stream in listener.incoming() {
                    // Read the whole request head, closing with unread data resets the connection on Windows
                    let mut stream = stream.unwrap();
                    let mut reader = BufReader::new(&stream);
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap() > 2 {
                        line.clear();
                    }
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest",
                        )
                        .unwrap();
                }
            })
            .expect("Failed to spawn test HTTP server thread");

        let mut client = Client::new();
        for _ in 0..3 {
            client
                .fetch(Request::get(format!("http://{server_addr}/")))
                .unwrap();
        }
    }

    #[test]
    fn test_client_multiple_requests() {
        // Start test server
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server_addr = listener.local_addr().unwrap();
        thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                loop {
                    let mut buf = [0; 512];
                    _ = stream.read(&mut buf);
                    stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: closed\r\n\r\ntest",
                    )
                    .unwrap();
                }
            })
            .expect("Failed to spawn test HTTP server thread");

        // Create client and fetch multiple requests
        let mut client = Client::new();
        for _ in 0..10 {
            client
                .fetch(Request::get(format!("http://{server_addr}/")))
                .unwrap();
        }
    }

    #[test]
    fn test_client_follows_redirects() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server_addr = listener.local_addr().unwrap();
        let server = thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                let (stream, client_addr) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut paths = Vec::new();
                for response in [
                    &b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n"[..],
                    &b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone"[..],
                ] {
                    let req = Request::read_from_reader(&mut reader, client_addr).unwrap();
                    paths.push(req.url.path().to_string());
                    reader.get_mut().write_all(response).unwrap();
                }
                paths
            })
            .expect("Failed to spawn test HTTP server thread");

        let res = Client::new()
            .fetch(Request::get(format!("http://{server_addr}/start")))
            .unwrap();
        assert_eq!(res.body, b"done");
        assert_eq!(server.join().unwrap(), ["/start", "/next"]);
    }
}

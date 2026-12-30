/*
 * Copyright (c) 2023-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str::{self, FromStr};
use std::time::Duration;

use url::Url;

use crate::MAX_REDIRECTS;
use crate::client::MaybeHttpsStream;
use crate::enums::{Method, Status, Version};
use crate::error::HttpError;
use crate::header_map::HeaderMap;
use crate::parse::{BodyReader, ParseError, read_body, read_headers, read_line};
use crate::response::{InvalidResponseError, Response};
use crate::response_stream::ResponseStream;

// MARK: Request
/// HTTP request
#[derive(Clone)]
pub struct Request {
    /// HTTP version
    pub version: Version,
    /// URL
    pub url: Url,
    /// Method
    pub method: Method,
    /// Headers
    pub headers: HeaderMap,
    /// Parameters (mostly added for small-router)
    pub params: HashMap<String, String>,
    /// Body
    pub body: Option<Vec<u8>>,
    /// Client address
    pub client_addr: SocketAddr,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            version: Version::Http1_1,
            url: Url::from_str("http://localhost").expect("Should parse"),
            method: Method::Get,
            headers: HeaderMap::new(),
            params: HashMap::new(),
            body: None,
            client_addr: (Ipv4Addr::LOCALHOST, 0).into(),
        }
    }
}

impl Request {
    /// Create new request
    pub fn new() -> Self {
        Self::default()
    }

    /// Create new request with method
    pub fn with_method(method: Method) -> Self {
        Self {
            method,
            ..Self::default()
        }
    }

    /// Create new request with URL
    pub fn with_url(url: impl AsRef<str>) -> Self {
        Self {
            url: url.as_ref().parse().expect("Invalid url"),
            ..Self::default()
        }
    }

    /// Create new request with specific method and URL
    pub fn with_method_and_url(method: Method, url: impl AsRef<str>) -> Self {
        Self {
            method,
            url: url.as_ref().parse().expect("Invalid url"),
            ..Self::default()
        }
    }

    /// Create new GET request with URL
    pub fn get(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Get, url)
    }

    /// Create new HEAD request with URL
    pub fn head(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Head, url)
    }

    /// Create new POST request with URL
    pub fn post(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Post, url)
    }

    /// Create new PUT request with URL
    pub fn put(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Put, url)
    }

    /// Create new DELETE request with URL
    pub fn delete(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Delete, url)
    }

    /// Create new CONNECT request with URL
    pub fn connect(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Connect, url)
    }

    /// Create new OPTIONS request with URL
    pub fn options(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Options, url)
    }

    /// Create new TRACE request with URL
    pub fn trace(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Trace, url)
    }

    /// Create new PATCH request with URL
    pub fn patch(url: impl AsRef<str>) -> Self {
        Self::with_method_and_url(Method::Patch, url)
    }

    /// Set URL
    pub fn url(mut self, url: Url) -> Self {
        self.url = url;
        self
    }

    /// Set method
    pub const fn method(mut self, method: Method) -> Self {
        self.method = method;
        self
    }

    /// Set header
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    /// Set the `Authorization` header to a bearer token
    pub fn bearer_auth(self, token: impl Display) -> Self {
        self.header("Authorization", format!("Bearer {token}"))
    }

    /// Set body
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Set JSON body
    #[cfg(feature = "json")]
    pub fn json(mut self, value: impl serde::Serialize) -> Self {
        self.headers
            .insert("Content-Type".to_string(), "application/json".to_string());
        self.body = Some(
            serde_json::to_string(&value)
                .expect("Can't serialize json")
                .into(),
        );
        self
    }

    /// Set URL-encoded form body from a slice of key-value pairs.
    #[cfg(feature = "form")]
    pub fn urlencoded(mut self, data: &[(&str, &str)]) -> Self {
        self.headers.insert(
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        );
        self.body = Some(
            serde_urlencoded::to_string(data)
                .expect("Can't serialize urlencoded")
                .into_bytes(),
        );
        self
    }

    /// Parse the request body based on the Content-Type header.
    ///
    /// Supports:
    /// - `application/json` (requires `json` feature)
    /// - `application/x-www-form-urlencoded` (requires `form` feature)
    ///
    /// Fails with `Status::UnsupportedMediaType` if the Content-Type is missing or unsupported.
    /// Fails with `Status::BadRequest` if the body cannot be deserialized.
    #[cfg(any(feature = "json", feature = "form"))]
    pub fn parse_body<T: serde::de::DeserializeOwned>(&self) -> Result<T, HttpError> {
        let content_type = self
            .headers
            .get("Content-Type")
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase();

        let body = self.body.as_deref().unwrap_or(&[]);

        match content_type.as_str() {
            #[cfg(feature = "json")]
            "application/json" => {
                serde_json::from_slice(body).map_err(|_| Status::BadRequest.into())
            }
            #[cfg(feature = "form")]
            "application/x-www-form-urlencoded" => {
                serde_urlencoded::from_bytes(body).map_err(|_| Status::BadRequest.into())
            }
            _ => Err(Status::UnsupportedMediaType.into()),
        }
    }

    /// Parse the query string, fails with `Status::BadRequest` when it doesn't fit. Give `T`
    /// `#[serde(default)]` for requests without a query string.
    #[cfg(feature = "form")]
    pub fn parse_query<T: serde::de::DeserializeOwned>(&self) -> Result<T, HttpError> {
        serde_urlencoded::from_str(self.url.query().unwrap_or_default())
            .map_err(|_| Status::BadRequest.into())
    }

    /// Parse a route parameter, fails with `Status::BadRequest` when it is missing or invalid
    pub fn param<T: FromStr>(&self, name: &str) -> Result<T, HttpError> {
        self.params
            .get(name)
            .and_then(|value| value.parse().ok())
            .ok_or(Status::BadRequest.into())
    }
}

impl Request {
    pub(crate) fn read_from_reader(
        reader: &mut dyn BufRead,
        client_addr: SocketAddr,
    ) -> Result<Request, InvalidRequestError> {
        // Read first line
        let (method, path, version) = {
            let line = read_line(reader).map_err(InvalidRequestError::from)?;
            let [method, path, version] = line.split(' ').collect::<Vec<_>>()[..] else {
                return Err(InvalidRequestError("Invalid request line".to_string()));
            };
            // Only the origin form, others would change the URL authority below
            if !path.starts_with('/') {
                return Err(InvalidRequestError("Invalid request target".to_string()));
            }
            (
                method
                    .parse()
                    .map_err(|_| InvalidRequestError("Can't parse method".to_string()))?,
                path.to_string(),
                version
                    .parse()
                    .map_err(|_| InvalidRequestError("Can't parse HTTP version".to_string()))?,
            )
        };

        // Read headers and body
        let mut headers = HeaderMap::new();
        read_headers(reader, &mut headers, &[])?;
        if headers.get_all("Host").count() > 1
            || headers
                .get("Host")
                .is_some_and(|host| host.contains(['/', '?', '#', '@', '\\']))
        {
            return Err(InvalidRequestError("Invalid Host header".to_string()));
        }
        // HTTP/1.0 has no Transfer-Encoding, so a proxy may frame such a body differently
        if version == Version::Http1_0 && headers.contains_key("Transfer-Encoding") {
            return Err(InvalidRequestError(
                "HTTP/1.0 request with Transfer-Encoding".to_string(),
            ));
        }
        let body = read_body(reader, &headers, crate::MAX_REQUEST_BODY)?;

        // Parse URL
        let url = Url::from_str(&if version == Version::Http1_1 {
            format!(
                "http://{}{}",
                headers.get("Host").ok_or(InvalidRequestError(
                    "HTTP version is 1.1 but Host header is not set".to_string()
                ))?,
                path
            )
        } else {
            format!("http://localhost{path}")
        })
        .map_err(|_| InvalidRequestError("Can't parse request url".to_string()))?;

        Ok(Request {
            version,
            url,
            method,
            headers,
            params: HashMap::new(),
            body,
            client_addr,
        })
    }

    #[cfg(feature = "cgi")]
    pub(crate) fn from_cgi_env() -> Result<Request, InvalidRequestError> {
        use std::env;
        use std::io::Read;

        // Read method, path and version
        let method = env::var("REQUEST_METHOD")
            .ok()
            .and_then(|m| m.parse().ok())
            .ok_or(InvalidRequestError(
                "Can't read REQUEST_METHOD from env".to_string(),
            ))?;
        let mut path = env::var("PATH_INFO")
            .map_err(|_| InvalidRequestError("Can't read PATH_INFO from env".to_string()))?;
        if path.is_empty() {
            path = "/".to_string();
        }
        if let Ok(query_string) = env::var("QUERY_STRING")
            && !query_string.is_empty()
        {
            path = format!("{path}?{query_string}");
        }
        let version = match env::var("SERVER_PROTOCOL").as_deref() {
            Ok("HTTP/1.0") => Version::Http1_0,
            _ => Version::Http1_1,
        };

        // Read headers
        let mut headers = HeaderMap::new();
        for (key, value) in env::vars() {
            if let Some(key) = key.strip_prefix("HTTP_") {
                headers.insert(key.replace('_', "-"), value);
            }
        }

        // Read body
        let mut body = None;
        if let Ok(content_length) = env::var("CONTENT_LENGTH")
            && let Ok(content_length) = content_length.parse::<usize>()
        {
            if content_length > crate::MAX_REQUEST_BODY {
                return Err(InvalidRequestError("Content-Length too large".to_string()));
            }
            if content_length > 0 {
                let mut buffer = vec![0; content_length];
                io::stdin().read_exact(&mut buffer).map_err(|_| {
                    InvalidRequestError(
                        "Can't read Content-Length amount of bytes from stdin".to_string(),
                    )
                })?;
                body = Some(buffer);
            }
        }

        // Read remote address
        let client_addr = if let Ok(mut remote_addr) = env::var("REMOTE_ADDR") {
            if remote_addr.starts_with("::ffff:") {
                remote_addr = remote_addr.trim_start_matches("::ffff:").to_string();
            }
            let remote_port = env::var("REMOTE_PORT").unwrap_or_else(|_| "0".to_string());
            format!("{remote_addr}:{remote_port}")
                .parse()
                .map_err(|_| {
                    InvalidRequestError("Can't parse REMOTE_ADDR and REMOTE_PORT".to_string())
                })?
        } else {
            (Ipv4Addr::LOCALHOST, 0).into()
        };

        // Parse URL
        let url = Url::from_str(&if version == Version::Http1_1 {
            format!(
                "http://{}{}",
                headers.get("Host").ok_or(InvalidRequestError(
                    "HTTP version is 1.1 but Host header is not set".to_string()
                ))?,
                path
            )
        } else {
            format!("http://localhost{path}")
        })
        .map_err(|_| InvalidRequestError("Can't parse request url".to_string()))?;

        Ok(Request {
            version,
            url,
            method,
            headers,
            params: HashMap::new(),
            body,
            client_addr,
        })
    }

    /// Get the direct client IP address.
    ///
    /// Proxy forwarding headers are intentionally ignored because they can be supplied by any
    /// client. Use [`Self::ip_from_trusted_proxies`] when the server runs behind a trusted proxy.
    /// IPv4 clients of a dual stack socket are given as IPv4, not as IPv4-mapped IPv6 addresses.
    pub const fn ip(&self) -> IpAddr {
        self.client_addr.ip().to_canonical()
    }

    /// Get the forwarded client IP address when the direct peer is a trusted proxy.
    ///
    /// Proxies append the address they received a request from to `X-Forwarded-For`, so only
    /// its last address that is not a trusted proxy is the client, earlier values can be forged
    /// by it. Without that header `X-Real-IP` is used. Forwarding headers are ignored unless the
    /// direct peer address appears in `trusted_proxies`. Addresses are compared and returned in
    /// their canonical form, so an IPv4-mapped peer still matches an IPv4 proxy.
    pub fn ip_from_trusted_proxies(&self, trusted_proxies: &[IpAddr]) -> IpAddr {
        let is_trusted = |ip: IpAddr| {
            trusted_proxies
                .iter()
                .any(|proxy| proxy.to_canonical() == ip)
        };
        if !is_trusted(self.ip()) {
            return self.ip();
        }
        let forwarded = self
            .headers
            .get_all("X-Forwarded-For")
            .flat_map(|value| value.split(','))
            .collect::<Vec<_>>();
        if forwarded.is_empty() {
            return self
                .headers
                .get("X-Real-IP")
                .and_then(parse_forwarded_ip)
                .unwrap_or_else(|| self.ip());
        }
        forwarded
            .iter()
            .rev()
            .map(|value| parse_forwarded_ip(value))
            .find(|ip| !ip.is_some_and(is_trusted))
            .flatten()
            .unwrap_or_else(|| self.ip())
    }

    /// Get the value of a cookie from the `Cookie` headers.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.headers
            .get_all("Cookie")
            .flat_map(|header| header.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
    }

    /// Write request to TCP stream
    pub fn write_to_stream(&mut self, stream: &mut dyn Write, keep_alive: bool) {
        // Finish headers
        let host = self.url.host().expect("No host in URL");
        self.headers.insert(
            "Host".to_string(),
            if host.contains(':') {
                if let Some(port) = self.url.port() {
                    format!("[{host}]:{port}")
                } else {
                    format!("[{host}]")
                }
            } else if let Some(port) = self.url.port() {
                format!("{host}:{port}")
            } else {
                host.to_string()
            },
        );
        self.headers.insert(
            "Content-Length".to_string(),
            if let Some(body) = &self.body {
                body.len()
            } else {
                0
            }
            .to_string(),
        );
        if self.version == Version::Http1_1 {
            self.headers.insert_connection(keep_alive);
        }

        // Write request
        let path = self.url.path();
        let path = if let Some(query) = self.url.query() {
            format!("{path}?{query}")
        } else {
            path.to_string()
        };
        _ = write!(stream, "{} {} HTTP/1.1\r\n", self.method, path);
        self.headers.write_to(stream, "\r\n");
        _ = write!(stream, "\r\n");
        if let Some(body) = &self.body {
            _ = stream.write_all(body);
        }
    }

    /// Fetch request with http client, following redirects
    pub fn fetch(self) -> Result<Response, FetchError> {
        fetch_with_redirects(self, |request| {
            let mut stream = MaybeHttpsStream::connect(&request.url)?;
            request.write_to_stream(&mut stream, false);
            let res = Response::read_from_reader(&mut BufReader::new(stream), request.method)?;
            Ok((res, ()))
        })
        .map(|(res, ())| res)
    }

    /// Fetch request with http client, following redirects, and stream the response body.
    ///
    /// The body has no size limit. `timeout` is the longest wait for the server to send more data,
    /// not the time of the whole download.
    pub fn fetch_stream(self, timeout: Duration) -> Result<ResponseStream, FetchError> {
        let (res, body) = fetch_with_redirects(self, |request| {
            let mut stream = MaybeHttpsStream::connect(&request.url)?;
            stream.set_read_timeout(Some(timeout))?;
            request.write_to_stream(&mut stream, false);
            let mut reader = BufReader::new(stream);
            let res = Response::read_head(&mut reader)?;
            let body = BodyReader::for_response(reader, &res.headers, res.has_body(request.method))
                .map_err(|err| FetchError(err.to_string()))?;
            Ok((res, body))
        })?;
        Ok(ResponseStream::new(res, body))
    }
}

/// Fetch a request with `fetch_once`, following redirects. The response comes with a `T` for the
/// parts that `fetch_once` did not read yet.
pub(crate) fn fetch_with_redirects<T>(
    mut request: Request,
    mut fetch_once: impl FnMut(&mut Request) -> Result<(Response, T), FetchError>,
) -> Result<(Response, T), FetchError> {
    for _ in 0..=MAX_REDIRECTS {
        let (res, rest) = fetch_once(&mut request)?;
        if !matches!(
            res.status,
            Status::MovedPermanently
                | Status::Found
                | Status::SeeOther
                | Status::TemporaryRedirect
                | Status::PermanentRedirect
        ) {
            return Ok((res, rest));
        }

        let location = res
            .headers
            .get("Location")
            .ok_or_else(|| FetchError("Redirect has no Location header".to_string()))?;
        let url = request
            .url
            .join(location)
            .map_err(|e| FetchError(e.to_string()))?;
        if request.url.scheme() == "https" && url.scheme() != "https" {
            return Err(FetchError("Refusing HTTPS to HTTP redirect".to_string()));
        }
        if (url.scheme(), url.host(), url.port())
            != (request.url.scheme(), request.url.host(), request.url.port())
        {
            request.headers.remove("Authorization");
            request.headers.remove("Cookie");
        }
        if res.status == Status::SeeOther
            || (matches!(res.status, Status::MovedPermanently | Status::Found)
                && request.method == Method::Post)
        {
            request.method = Method::Get;
            request.body = None;
            request.headers.remove("Content-Type");
        }
        request.url = url;
    }
    Err(FetchError("Too many redirects".to_string()))
}

// MARK: InvalidRequestError
#[derive(Debug)]
pub(crate) struct InvalidRequestError(String);

impl From<ParseError> for InvalidRequestError {
    fn from(error: ParseError) -> Self {
        Self(error.to_string())
    }
}

impl Display for InvalidRequestError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "Invalid request: {}", self.0)
    }
}

impl Error for InvalidRequestError {}

// MARK: Trusted proxies
/// Parse the comma-separated IP addresses of trusted reverse proxies in the `TRUSTED_PROXIES`
/// environment variable, for [`Request::ip_from_trusted_proxies`]. Unset means no trusted proxies.
pub fn trusted_proxies_from_env() -> Result<Vec<IpAddr>, InvalidTrustedProxyError> {
    std::env::var("TRUSTED_PROXIES")
        .map(|value| parse_trusted_proxies(&value))
        .unwrap_or_else(|_| Ok(Vec::new()))
}

/// Parse an address of a forwarding header in its canonical form, some proxies add a port like
/// `203.0.113.10:5678` or `[2001:db8::1]:443`
fn parse_forwarded_ip(value: &str) -> Option<IpAddr> {
    let value = value.trim();
    value
        .parse::<IpAddr>()
        .or_else(|_| value.parse::<SocketAddr>().map(|addr| addr.ip()))
        .ok()
        .map(|ip| ip.to_canonical())
}

fn parse_trusted_proxies(value: &str) -> Result<Vec<IpAddr>, InvalidTrustedProxyError> {
    value
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .parse::<IpAddr>()
                .map(|ip| ip.to_canonical())
                .map_err(|_| InvalidTrustedProxyError(value.to_string()))
        })
        .collect()
}

/// Invalid trusted proxy IP address error
#[derive(Debug)]
pub struct InvalidTrustedProxyError(String);

impl Display for InvalidTrustedProxyError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "invalid trusted proxy IP address: {}", self.0)
    }
}

impl Error for InvalidTrustedProxyError {}

// MARK: FetchError
/// HTTP client fetch error
#[derive(Debug)]
pub struct FetchError(pub(crate) String);

impl Display for FetchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "Fetch error: {}", self.0)
    }
}

impl From<io::Error> for FetchError {
    fn from(err: io::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<InvalidResponseError> for FetchError {
    fn from(err: InvalidResponseError) -> Self {
        Self(err.to_string())
    }
}

impl Error for FetchError {}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::{Ipv4Addr, TcpListener};
    use std::thread;

    use super::*;

    #[test]
    fn test_bearer_auth() {
        let req = Request::get("http://localhost/").bearer_auth("token");
        assert_eq!(req.headers.get("Authorization"), Some("Bearer token"));
    }

    #[test]
    fn test_param() {
        let mut req = Request::get("http://localhost/");
        req.params.insert("id".to_string(), "42".to_string());
        assert_eq!(req.param::<u64>("id").unwrap(), 42);
        assert_eq!(
            req.param::<u64>("other").unwrap_err().status(),
            Status::BadRequest
        );
        req.params.insert("id".to_string(), "nope".to_string());
        assert_eq!(
            req.param::<u64>("id").unwrap_err().status(),
            Status::BadRequest
        );
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_parse_body() {
        let req = Request::post("http://localhost/").json(vec![1, 2]);
        assert_eq!(req.parse_body::<Vec<u8>>().unwrap(), [1, 2]);
        assert_eq!(
            req.parse_body::<String>().unwrap_err().status(),
            Status::BadRequest
        );
        let req = Request::post("http://localhost/").body("[]");
        assert_eq!(
            req.parse_body::<Vec<u8>>().unwrap_err().status(),
            Status::UnsupportedMediaType
        );
    }

    #[test]
    #[cfg(feature = "form")]
    fn test_parse_query() {
        let req = Request::get("http://localhost/?page=2");
        let query = req.parse_query::<HashMap<String, u64>>().unwrap();
        assert_eq!(query.get("page"), Some(&2));
        let req = Request::get("http://localhost/?page=two");
        assert_eq!(
            req.parse_query::<HashMap<String, u64>>()
                .unwrap_err()
                .status(),
            Status::BadRequest
        );
        let req = Request::get("http://localhost/");
        assert!(
            req.parse_query::<HashMap<String, u64>>()
                .unwrap()
                .is_empty()
        );
    }

    fn fetch_from_local_server(response: &'static [u8]) -> Response {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server_addr = listener.local_addr().unwrap();
        let server = thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                let (stream, client_addr) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                Request::read_from_reader(&mut reader, client_addr).unwrap();
                let mut stream = reader.into_inner();
                stream.write_all(response).unwrap();
                stream.flush().unwrap();
            })
            .expect("Failed to spawn test HTTP server thread");

        let res = Request::get(format!("http://{server_addr}/"))
            .fetch()
            .unwrap();
        server.join().unwrap();
        res
    }

    #[test]
    fn test_read_from_stream() {
        let mut stream = &b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"[..];
        let request =
            Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into()).unwrap();
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.url.to_string(), "http://localhost/");
        assert_eq!(request.version, Version::Http1_1);
        assert_eq!(request.headers.get("Host").unwrap(), "localhost");
    }

    #[test]
    fn test_read_from_stream_with_body() {
        let mut stream =
            &b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 13\r\n\r\nHello, world!"[..];
        let request =
            Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into()).unwrap();
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.url.to_string(), "http://localhost/");
        assert_eq!(request.version, Version::Http1_1);
        assert_eq!(request.headers.get("Host").unwrap(), "localhost");
        assert_eq!(request.body.unwrap(), b"Hello, world!");
    }

    #[test]
    fn test_read_from_stream_with_body_lowercase_headers() {
        let mut stream =
            &b"POST / HTTP/1.1\r\nhost: localhost\r\ncontent-Length: 13\r\n\r\nHello, world!"[..];
        let request =
            Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into()).unwrap();
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.url.to_string(), "http://localhost/");
        assert_eq!(request.version, Version::Http1_1);
        assert_eq!(request.headers.get("Host").unwrap(), "localhost");
        assert_eq!(request.body.unwrap(), b"Hello, world!");
    }

    #[test]
    fn test_read_chunked_request_trailers_before_pipelined_request() {
        let input = b"POST /first HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\nX-Checksum: valid\r\n\r\nGET /second HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let mut reader = BufReader::new(&input[..]);
        let client_addr = (Ipv4Addr::LOCALHOST, 12345).into();

        let first = Request::read_from_reader(&mut reader, client_addr).unwrap();
        assert_eq!(first.url.path(), "/first");
        assert_eq!(first.body.as_deref(), Some(b"test".as_slice()));
        assert_eq!(first.headers.get("X-Checksum"), None);

        let second = Request::read_from_reader(&mut reader, client_addr).unwrap();
        assert_eq!(second.url.path(), "/second");
    }

    #[test]
    fn test_invalid_request_error() {
        let mut stream = &b"INVALID REQUEST"[..];
        let result = Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into());
        assert!(result.is_err());
    }

    #[test]
    fn test_rejects_ambiguous_request_framing() {
        for input in [
            "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: localhost\r\nHost: example.com\r\n\r\n",
            "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ] {
            let mut stream = input.as_bytes();
            assert!(
                Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into())
                    .is_err()
            );
        }
    }

    #[test]
    fn test_parses_only_http1_versions() {
        let version = |version: &str| {
            let input = format!("GET / {version}\r\nHost: localhost\r\n\r\n");
            Request::read_from_reader(&mut input.as_bytes(), (Ipv4Addr::LOCALHOST, 12345).into())
                .map(|request| request.version)
                .ok()
        };
        assert_eq!(version("HTTP/1.0"), Some(Version::Http1_0));
        assert_eq!(version("HTTP/1.1"), Some(Version::Http1_1));
        assert_eq!(version("HTTP/1.2"), Some(Version::Http1_1));
        for invalid in ["HTTP/2.0", "HTTP/1.1x", "HTTP/1.", "FTP/1.1", "http/1.1"] {
            assert_eq!(version(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn test_rejects_overlong_or_unterminated_request_lines() {
        let overlong = format!(
            "GET /{} HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "a".repeat(8192)
        );
        assert!(
            Request::read_from_reader(
                &mut overlong.as_bytes(),
                (Ipv4Addr::LOCALHOST, 12345).into()
            )
            .is_err()
        );

        let mut unterminated = &b"GET / HTTP/1.1"[..];
        assert!(
            Request::read_from_reader(&mut unterminated, (Ipv4Addr::LOCALHOST, 12345).into())
                .is_err()
        );
    }

    #[test]
    fn test_rejects_unsafe_request_targets_and_hosts() {
        for input in [
            "GET @evil.example/ HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "GET * HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: user@evil.example\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: evil.example/path\r\n\r\n",
        ] {
            let mut stream = input.as_bytes();
            assert!(
                Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into())
                    .is_err(),
                "input: {input:?}"
            );
        }
    }

    #[test]
    fn test_rejects_framing_headers_in_trailers() {
        let mut stream = &b"POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nContent-Length: 0\r\n\r\n"[..];
        assert!(
            Request::read_from_reader(&mut stream, (Ipv4Addr::LOCALHOST, 12345).into()).is_err()
        );
    }

    #[test]
    fn test_write_to_stream() {
        let mut request = Request::get("http://localhost/").header("Host", "localhost");

        let mut buffer = Vec::new();
        request.write_to_stream(&mut buffer, false);
        assert!(buffer.starts_with(b"GET / HTTP/1.1\r\n"));
    }

    #[test]
    fn test_write_to_stream_preserves_connection_header() {
        let mut request = Request::get("http://localhost/").header("Connection", "Upgrade");
        let mut buffer = Vec::new();

        request.write_to_stream(&mut buffer, false);

        let request = String::from_utf8(buffer).unwrap();
        assert!(request.contains("\r\nConnection: Upgrade\r\n"));
        assert!(!request.contains("\r\nConnection: close\r\n"));
    }

    #[test]
    fn test_write_to_stream_with_body() {
        let mut request = Request::post("http://localhost/")
            .header("Host", "localhost")
            .body("Hello, world!");

        let mut buffer = Vec::new();
        request.write_to_stream(&mut buffer, false);
        assert!(buffer.starts_with(b"POST / HTTP/1.1\r\n"));
    }

    #[test]
    fn test_header_builder_uses_last_value() {
        let request = Request::get("http://localhost/")
            .header("X-Test", "first")
            .header("x-test", "second");

        assert_eq!(request.headers.get("X-Test"), Some("second"));
        assert_eq!(request.headers.get_all("x-test").count(), 1);
    }

    #[test]
    fn test_ip_ignores_untrusted_forwarding_headers() {
        let request = Request::new()
            .header("X-Forwarded-For", "203.0.113.10")
            .header("X-Real-IP", "203.0.113.11");

        assert_eq!(request.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(
            request.ip_from_trusted_proxies(&[]),
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        );
    }

    #[test]
    fn test_cookie() {
        let mut request = Request::new().header("Cookie", "a=1; session=abc");
        request
            .headers
            .append("Cookie".to_string(), "b=2".to_string());
        assert_eq!(request.cookie("session"), Some("abc"));
        assert_eq!(request.cookie("b"), Some("2"));
        assert_eq!(request.cookie("sess"), None);
        assert_eq!(Request::new().cookie("a"), None);
    }

    #[test]
    fn test_parse_trusted_proxies() {
        assert_eq!(
            parse_trusted_proxies(" 172.20.0.19, ::1,").unwrap(),
            [
                IpAddr::from([172, 20, 0, 19]),
                IpAddr::from(std::net::Ipv6Addr::LOCALHOST)
            ]
        );
        assert_eq!(
            parse_trusted_proxies("::ffff:172.20.0.19").unwrap(),
            [IpAddr::from([172, 20, 0, 19])]
        );
        assert!(parse_trusted_proxies("").unwrap().is_empty());
        assert!(parse_trusted_proxies("127.0.0.1, proxy").is_err());
    }

    #[test]
    fn test_ip_uses_forwarding_header_from_trusted_proxy() {
        let localhost = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let request = Request::new().header("X-Forwarded-For", "203.0.113.10");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost]),
            "203.0.113.10".parse::<IpAddr>().unwrap()
        );

        // The client forged the first address, the proxy appended the real one.
        let request = Request::new().header("X-Forwarded-For", "203.0.113.10, 198.51.100.20");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost]),
            "198.51.100.20".parse::<IpAddr>().unwrap()
        );

        // Addresses of trusted proxies in a proxy chain are skipped.
        let proxy = "10.0.0.2".parse::<IpAddr>().unwrap();
        let request = Request::new()
            .header("X-Forwarded-For", "203.0.113.10, 198.51.100.20, 10.0.0.2")
            .header("X-Real-IP", "203.0.113.11");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost, proxy]),
            "198.51.100.20".parse::<IpAddr>().unwrap()
        );

        let request = Request::new().header("X-Real-IP", "203.0.113.11");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost]),
            "203.0.113.11".parse::<IpAddr>().unwrap()
        );

        // Forwarded IPv6 clients and addresses with a port
        let request = Request::new().header("X-Forwarded-For", "2001:db8::1, [2001:db8::2]:443");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost]),
            "2001:db8::2".parse::<IpAddr>().unwrap()
        );
        let request = Request::new().header("X-Forwarded-For", "203.0.113.10:5678");
        assert_eq!(
            request.ip_from_trusted_proxies(&[localhost]),
            "203.0.113.10".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn test_ip_canonicalizes_ipv4_mapped_addresses() {
        // A dual stack socket gives IPv4 peers as IPv4-mapped IPv6 addresses
        let mut request = Request::new().header("X-Forwarded-For", "::ffff:203.0.113.10");
        request.client_addr = "[::ffff:172.20.0.19]:1234".parse().unwrap();
        let proxy = "172.20.0.19".parse::<IpAddr>().unwrap();
        assert_eq!(request.ip(), proxy);
        assert_eq!(
            request.ip_from_trusted_proxies(&[proxy]),
            "203.0.113.10".parse::<IpAddr>().unwrap()
        );
        assert_eq!(
            request.ip_from_trusted_proxies(&["::ffff:172.20.0.19".parse().unwrap()]),
            "203.0.113.10".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn test_write_to_stream_has_one_automatic_content_length() {
        let mut request = Request::post("http://localhost/")
            .header("content-length", "999")
            .body("test");
        let mut buffer = Vec::new();

        request.write_to_stream(&mut buffer, false);

        let request_text = String::from_utf8(buffer).unwrap();
        let content_lengths = request_text
            .lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("content-length:"))
            .collect::<Vec<_>>();
        assert_eq!(content_lengths, ["Content-Length: 4"]);
    }

    #[test]
    fn test_fetch_http1_0() {
        let res = fetch_from_local_server(b"HTTP/1.0 200 OK\r\nContent-Length: 4\r\n\r\ntest");
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.body, "test".as_bytes());
    }

    #[test]
    fn test_fetch_http1_1() {
        let res = fetch_from_local_server(
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest",
        );
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.body, "test".as_bytes());
    }

    #[test]
    fn test_fetch_follows_redirects() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::Builder::new()
            .name("test-http-server".to_string())
            .spawn(move || {
                let responses = [
                    "HTTP/1.1 303 See Other\r\nLocation: next\r\nContent-Length: 0\r\n\r\n".to_string(),
                    format!(
                        "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://localhost:{port}/final\r\nContent-Length: 0\r\n\r\n"
                    ),
                    "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone".to_string(),
                ];
                responses
                    .map(|response| {
                        let (stream, client_addr) = listener.accept().unwrap();
                        let mut reader = BufReader::new(stream);
                        let req = Request::read_from_reader(&mut reader, client_addr).unwrap();
                        reader.into_inner().write_all(response.as_bytes()).unwrap();
                        req
                    })
            })
            .expect("Failed to spawn test HTTP server thread");

        let res = Request::post(format!("http://127.0.0.1:{port}/start"))
            .header("Authorization", "Bearer secret")
            .body("data")
            .fetch()
            .unwrap();
        assert_eq!(res.body, b"done");

        let [start, next, last] = server.join().unwrap();
        assert_eq!((start.method, start.url.path()), (Method::Post, "/start"));
        assert_eq!((next.method, next.url.path()), (Method::Get, "/next"));
        assert_eq!(next.body, None);
        assert_eq!(next.headers.get("Authorization"), Some("Bearer secret"));
        assert_eq!(last.url.path(), "/final");
        assert_eq!(last.headers.get("Authorization"), None);
    }
}

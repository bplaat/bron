# Small-HTTP Rust library

A simple and small HTTP/1.1 server/client library.

## Getting Started

A simple example that opens an HTTP server and serves a response:

```rs
use std::net::{Ipv4Addr, TcpListener};
use small_http::{Request, Response};

fn handler(_req: &Request) -> Response {
    Response::with_body("Hello World!")
}

fn main() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 8080))
        .unwrap_or_else(|_| panic!("Can't bind to port"));
    small_http::serve(listener, handler);
}
```

A simple example of an HTTPS client that fetches a JSON response. This needs the `tls` feature:

```rs
#[derive(serde::Deserialize)]
struct IpInfo {
    hostname: String,
}

fn main() {
    let res = small_http::Request::get("https://ipinfo.io/json")
        .fetch()
        .expect("Can't fetch");
    println!("{}", String::from_utf8_lossy(&res.body));
    let ip_info = res.into_json::<IpInfo>().expect("Can't parse JSON");
    println!("Hostname: {}", ip_info.hostname);
}
```

`Request::fetch` and `Client::fetch` use connect and read/write timeouts and follow up to 5
redirects. They refuse HTTPS to HTTP downgrades and drop `Authorization` and `Cookie` headers on
cross-origin redirects.

### Errors as responses

`HttpError` is an error with a status and an optional JSON body that turns into a `Response`. The
request helpers fail with it, so a handler can stop early with `?`:

```rs
use small_http::{HttpError, Request, Response, Status};

fn handler(req: &Request) -> Result<Response, HttpError> {
    let id = req.param::<u64>("id")?; // 400 Bad Request when it isn't a number
    let body = req.parse_body::<serde_json::Value>()?; // 400 or 415 Unsupported Media Type
    if id == 0 {
        return Err(Status::NotFound.into());
    }
    Ok(Response::with_json(body))
}
```

### Serving files

`Response::with_file` streams a file and handles the `Range`, `If-Range`, `If-None-Match` and
`If-Modified-Since` headers, so audio and video players can seek and downloads can resume:

```rs
use std::fs::File;
use small_http::{Request, Response, Status};

fn handler(req: &Request) -> Response {
    File::open("song.mp3")
        .and_then(|file| Response::with_file(req, file, "audio/mpeg", None))
        .unwrap_or_else(|_| Response::with_status(Status::NotFound))
}
```

Use `Response::with_stream` for other bodies with a known length that don't have to be in memory.
Streamed bodies are sent on their own thread, so slow or paused clients don't hold a worker of the
thread pool. A client that reads nothing for an hour is disconnected.

`HEAD` requests get the headers of the response without its body.

### Downloading files

`Request::fetch_stream` returns a response that implements `Read`, without a limit on the size of the
body. The timeout is the longest wait for more data. Reading fails when the connection closes early,
continue the download with a `Range` header:

```rs
use std::fs::File;
use std::io;
use std::time::Duration;
use small_http::{Request, Status};

let mut res = Request::get("https://example.com/song.mp3")
    .header("Authorization", "Bearer token")
    .header("Range", "bytes=1000-")
    .fetch_stream(Duration::from_secs(30))?;
assert_eq!(res.status, Status::PartialContent);
io::copy(&mut res, &mut File::options().append(true).open("song.mp3")?)?;
```

See the [examples](examples/) for many more examples.

The multi-threaded server uses a scalable thread pool by default. Use
`small_http::serve_with_options` and `small_http::ThreadPoolOptions` to configure its minimum and
maximum worker thread counts and worker timeout.

## Important: reduce `url` dependencies

You can greatly reduce the dependencies of the [url](https://crates.io/crates/url) crate, by removing the `idna` support with the following crate update:

```sh
cargo update -p idna_adapter --precise 1.0.0
```

## License

Copyright © 2023-2025 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.

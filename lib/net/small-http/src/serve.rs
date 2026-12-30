/*
 * Copyright (c) 2023-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::Arguments;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::enums::{Method, Version};
use crate::request::{InvalidRequestError, Request};
use crate::response::Response;

/// Bind a listener to a port of all interfaces, dual stack for IPv6 and IPv4 clients. Falls back
/// to IPv4 only on systems without IPv6.
pub fn bind_all_interfaces(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv6Addr::UNSPECIFIED, port))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))
}

/// Start HTTP server single threaded
pub fn serve_single_threaded(
    listener: TcpListener,
    handler: impl Fn(&Request) -> Response + 'static,
) {
    // Listen for incoming tcp clients
    for stream in listener.incoming() {
        let Some(stream) = accepted(stream) else {
            continue;
        };
        if set_timeouts(&stream, Duration::from_secs(1)).is_err() {
            continue; // Client is already gone
        }

        // Read incoming request, handle it and write response
        let mut reader = BufReader::new(stream);
        let Ok(client_addr) = reader.get_ref().peer_addr() else {
            continue;
        };
        match read_request(&mut reader, client_addr) {
            Ok(request) => {
                let response = handler(&request);
                if streams_body(&request, &response) {
                    spawn_stream_thread(reader, move |reader| {
                        respond(reader, &request, response, false);
                    });
                } else {
                    respond(reader, &request, response, false);
                }
            }
            Err(err) => reject(&mut reader, client_addr, &err),
        }
    }
}

/// Start HTTP server
#[cfg(feature = "multi-threaded")]
pub fn serve(
    listener: TcpListener,
    handler: impl Fn(&Request) -> Response + Clone + Send + 'static,
) {
    serve_with_options(listener, threadpool::Options::default(), handler);
}

/// Start HTTP server with custom thread pool options
#[cfg(feature = "multi-threaded")]
pub fn serve_with_options(
    listener: TcpListener,
    thread_pool_options: threadpool::Options,
    handler: impl Fn(&Request) -> Response + Clone + Send + 'static,
) {
    // Create a scalable thread pool for incoming connections
    let pool = threadpool::ThreadPool::new_with_options(thread_pool_options);

    // Listen for incoming tcp clients
    for stream in listener.incoming() {
        let Some(stream) = accepted(stream) else {
            continue;
        };
        if set_timeouts(&stream, crate::KEEP_ALIVE_TIMEOUT).is_err() {
            continue; // Client is already gone
        }
        let handler = handler.clone();
        pool.execute(move || serve_connection(BufReader::new(stream), handler, None));
    }
}

/// Serve the requests of a connection until it closes. On the thread of a streamed response,
/// `streamed` is that response and the thread keeps the connection afterwards.
#[cfg(feature = "multi-threaded")]
fn serve_connection(
    mut reader: BufReader<TcpStream>,
    handler: impl Fn(&Request) -> Response + Send + 'static,
    mut streamed: Option<(Request, Response)>,
) {
    let on_stream_thread = streamed.is_some();
    loop {
        let (request, response) = match streamed.take() {
            Some(streamed) => streamed,
            None => {
                let Some(request) = read_next_request(&mut reader) else {
                    return;
                };
                let response = handler(&request);
                (request, response)
            }
        };
        if streams_body(&request, &response) && !on_stream_thread {
            spawn_stream_thread(reader, move |reader| {
                serve_connection(reader, handler, Some((request, response)));
            });
            return;
        }
        match respond(reader, &request, response, true) {
            Some(next_reader) => reader = next_reader,
            None => return,
        }
    }
}

/// Wait for the next request of a connection, `None` when there is none
#[cfg(feature = "multi-threaded")]
fn read_next_request(reader: &mut BufReader<TcpStream>) -> Option<Request> {
    match reader.fill_buf() {
        Ok([]) => return None,
        Ok(_) => {} // Data available continue
        Err(err) => {
            if !matches!(
                err.kind(),
                io::ErrorKind::WouldBlock
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionAborted
            ) {
                log_error(format_args!("Peeking tcp stream: {err:?}"));
            }
            return None;
        }
    }
    let client_addr = reader.get_ref().peer_addr().ok()?;
    match read_request(reader, client_addr) {
        Ok(request) => Some(request),
        Err(err) => {
            reject(reader, client_addr, &err);
            None
        }
    }
}

/// Accept errors like running out of file descriptors pass, so log them and wait a moment instead
/// of stopping the server
fn accepted(stream: io::Result<TcpStream>) -> Option<TcpStream> {
    stream
        .inspect_err(|err| {
            log_error(format_args!("Accepting tcp connection: {err}"));
            std::thread::sleep(crate::ACCEPT_ERROR_DELAY);
        })
        .ok()
}

/// Read a request within [`crate::REQUEST_READ_TIMEOUT`] in total, so a client that sends a byte
/// just before every read timeout can't keep a worker forever
fn read_request(
    reader: &mut BufReader<TcpStream>,
    client_addr: SocketAddr,
) -> Result<Request, InvalidRequestError> {
    let read_timeout = reader.get_ref().read_timeout().ok().flatten();
    let mut reader = DeadlineReader {
        reader,
        read_timeout: read_timeout.unwrap_or(crate::KEEP_ALIVE_TIMEOUT),
        deadline: Instant::now() + crate::REQUEST_READ_TIMEOUT,
    };
    let request = Request::read_from_reader(&mut reader, client_addr);
    _ = reader.reader.get_ref().set_read_timeout(read_timeout);
    request
}

/// Reader that shortens the read timeout of its stream to the time left until a deadline
struct DeadlineReader<'a> {
    reader: &'a mut BufReader<TcpStream>,
    read_timeout: Duration,
    deadline: Instant,
}

impl BufRead for DeadlineReader<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.reader.buffer().is_empty() {
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.reader
                .get_ref()
                .set_read_timeout(Some(left.min(self.read_timeout)))?;
        }
        self.reader.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.reader.consume(amount);
    }
}

impl Read for DeadlineReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let available = self.fill_buf()?;
        let amount = available.len().min(buf.len());
        buf[..amount].copy_from_slice(&available[..amount]);
        self.consume(amount);
        Ok(amount)
    }
}

fn set_timeouts(stream: &TcpStream, read_timeout: Duration) -> io::Result<()> {
    stream.set_read_timeout(Some(read_timeout))?;
    stream.set_write_timeout(Some(crate::IO_TIMEOUT))
}

fn streams_body(request: &Request, response: &Response) -> bool {
    response.is_streaming() && request.method != Method::Head
}

/// A client can take as long as a song to read a streamed body, or much longer when it is paused.
/// So like upgraded connections those get their own thread, which keeps the workers of the pool
/// free, and an hour to continue reading. After that a player can continue with a range request.
fn spawn_stream_thread(
    reader: BufReader<TcpStream>,
    serve: impl FnOnce(BufReader<TcpStream>) + Send + 'static,
) {
    if reader
        .get_ref()
        .set_write_timeout(Some(crate::STREAM_WRITE_TIMEOUT))
        .is_ok()
    {
        spawn_thread("http-stream", move || serve(reader));
    }
}

/// Spawn a thread for a connection, which is closed when [`crate::MAX_CONNECTION_THREADS`] are
/// running or the system is out of threads
fn spawn_thread(name: &str, run: impl FnOnce() + Send + 'static) {
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.fetch_sub(1, Ordering::Relaxed);
        }
    }

    if RUNNING.fetch_add(1, Ordering::Relaxed) >= crate::MAX_CONNECTION_THREADS {
        RUNNING.fetch_sub(1, Ordering::Relaxed);
        log_error(format_args!(
            "Too many connection threads, closing {name} connection"
        ));
        return;
    }
    let running = Running;
    if let Err(err) = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let _running = running;
            run();
        })
    {
        log_error(format_args!("Can't spawn {name} thread: {err}"));
    }
}

/// Write a response, returns the connection back when it can carry another request
fn respond(
    mut reader: BufReader<TcpStream>,
    request: &Request,
    mut response: Response,
    keep_alive: bool,
) -> Option<BufReader<TcpStream>> {
    // After a failed write the client can't find the start of a next response
    response
        .write_to_stream(reader.get_mut(), request, keep_alive)
        .ok()?;

    // If the response has a takeover function, start thread and move tcp stream
    if let Some(takeover) = response.takeover.take() {
        reader.get_ref().set_write_timeout(None).ok()?;
        spawn_thread("http-takeover", move || takeover(reader));
        return None;
    }

    // Close connection if HTTP/1.0 or Connection: close
    (keep_alive && request.version != Version::Http1_0 && !request.headers.closes_connection())
        .then_some(reader)
}

/// Answer an invalid request
fn reject(reader: &mut BufReader<TcpStream>, client_addr: SocketAddr, err: &InvalidRequestError) {
    _ = write!(reader.get_mut(), "HTTP/1.0 400 Bad Request\r\n\r\n");
    log_warn(format_args!("{err} from {}", client_addr.ip()));
}

fn log_warn(message: Arguments) {
    cfg_select! {
        feature = "log" => log::warn!("{message}"),
        _ => eprintln!("[small-http] Warning: {message}"),
    }
}

fn log_error(message: Arguments) {
    cfg_select! {
        feature = "log" => log::error!("{message}"),
        _ => eprintln!("[small-http] Error: {message}"),
    }
}

/// Serve CGI requests
#[cfg(feature = "cgi")]
pub fn serve_cgi(handler: impl Fn(&Request) -> Response) {
    let request = match Request::from_cgi_env() {
        Ok(req) => req,
        Err(_) => {
            println!("HTTP/1.0 400 Bad Request\r\n\r\n");
            _ = io::stdout().lock().flush();
            return;
        }
    };
    let mut response = handler(&request);
    let mut stdout = io::stdout().lock();
    response.write_to_cgi_stdout(&mut stdout, &request);
    _ = stdout.flush();
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpStream;
    use std::sync::mpsc;
    use std::thread;

    use super::*;
    use crate::enums::Status;
    #[cfg(feature = "multi-threaded")]
    use crate::file::tests::TestFile;
    use crate::request::Request;

    fn spawn_test_thread(name: &str, function: impl FnOnce() + Send + 'static) {
        thread::Builder::new()
            .name(name.to_string())
            .spawn(function)
            .expect("Failed to spawn test thread");
    }

    #[test]
    fn test_deadline_stops_slow_requests() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut reader = BufReader::new(listener.accept().unwrap().0);
        spawn_test_thread("test-slow-client", move || {
            // A byte every 50 ms never hits the read timeout of a second
            for byte in b"GET / HTTP/1.1\r\n".repeat(10) {
                if client.write_all(&[byte]).is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });

        let started = Instant::now();
        let mut slow = DeadlineReader {
            reader: &mut reader,
            read_timeout: Duration::from_secs(1),
            deadline: started + Duration::from_millis(200),
        };
        // The last read before the deadline can time out on its own, with WouldBlock on Unix
        let err = slow.read_to_end(&mut Vec::new()).unwrap_err();
        assert!(matches!(
            err.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn test_serve_single_threaded() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Failed to bind address");
        let addr = listener.local_addr().unwrap();

        spawn_test_thread("test-single-threaded-server", move || {
            serve_single_threaded(listener, |_req| Response::with_status(Status::Ok));
        });

        let mut stream = TcpStream::connect(addr).expect("Failed to connect to server");
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("Failed to write to stream");

        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .expect("Failed to read from stream");
        assert!(response.starts_with(b"HTTP/1.1 200 OK"));
    }

    #[test]
    fn test_takeover_preserves_buffered_bytes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Failed to bind address");
        let addr = listener.local_addr().unwrap();
        let (sender, receiver) = mpsc::channel();

        spawn_test_thread("test-takeover-server", move || {
            serve_single_threaded(listener, move |_req| {
                let sender = sender.clone();
                Response::with_status(Status::SwitchingProtocols).takeover(move |mut reader| {
                    let mut protocol_data = [0; 5];
                    reader.read_exact(&mut protocol_data).unwrap();
                    sender.send(protocol_data).unwrap();
                })
            });
        });

        let mut stream = TcpStream::connect(addr).expect("Failed to connect to server");
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\nhello")
            .expect("Failed to write to stream");

        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
            *b"hello"
        );
    }

    #[test]
    #[cfg(feature = "multi-threaded")]
    fn test_serve() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Failed to bind address");
        let addr = listener.local_addr().unwrap();

        spawn_test_thread("test-multi-threaded-server", move || {
            serve_with_options(
                listener,
                crate::ThreadPoolOptions {
                    min_worker_threads: 1,
                    max_worker_threads: 2,
                    worker_timeout: Duration::from_millis(20),
                },
                |_req| Response::with_status(Status::Ok),
            );
        });

        for _ in 0..10 {
            let mut stream = TcpStream::connect(addr).expect("Failed to connect to server");
            stream
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .expect("Failed to write to stream");

            let mut response = Vec::new();
            stream
                .read_to_end(&mut response)
                .expect("Failed to read from stream");
            assert!(response.starts_with(b"HTTP/1.1 200 OK"));
        }
    }

    #[test]
    #[cfg(feature = "multi-threaded")]
    fn test_serve_pipelined_requests() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Failed to bind address");
        let addr = listener.local_addr().unwrap();
        spawn_test_thread("test-pipelined-server", move || {
            serve(listener, |request| {
                Response::with_status(Status::Ok).body(request.url.path())
            });
        });

        let mut stream = TcpStream::connect(addr).expect("Failed to connect to server");
        stream
            .write_all(
                b"GET /first HTTP/1.1\r\nHost: localhost\r\n\r\nGET /second HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .expect("Failed to write pipelined requests");
        let mut reader = BufReader::new(stream);

        let first = Response::read_from_buffered_stream(&mut reader).unwrap();
        assert_eq!(first.body, b"/first");
        let second = Response::read_from_buffered_stream(&mut reader).unwrap();
        assert_eq!(second.body, b"/second");
    }

    /// Start a server with one worker that serves a file at /file
    #[cfg(feature = "multi-threaded")]
    fn start_file_server(name: &str, content: &[u8]) -> (String, TestFile) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let test_file = TestFile::new(name, content);
        let path = test_file.0.clone();
        spawn_test_thread("test-file-server", move || {
            let options = crate::ThreadPoolOptions {
                min_worker_threads: 1,
                max_worker_threads: 1,
                worker_timeout: Duration::from_secs(1),
            };
            serve_with_options(listener, options, move |req| match req.url.path() {
                "/file" => {
                    let file = std::fs::File::open(&path).unwrap();
                    Response::with_file(req, file, "audio/mpeg", None).unwrap()
                }
                "/truncated" => Response::with_stream(&b"1234"[..], 10),
                _ => Response::with_body("small"),
            });
        });
        (format!("http://{addr}"), test_file)
    }

    #[test]
    #[cfg(feature = "multi-threaded")]
    fn test_ranges_and_head_keep_connection_alive() {
        let (url, _file) = start_file_server("keep-alive", b"0123456789");
        let stream = TcpStream::connect(url.trim_start_matches("http://")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(stream);

        // Send all requests over the same connection
        for (method, path, range, status, length, body) in [
            (Method::Get, "/file", "", Status::Ok, "10", "0123456789"),
            (Method::Head, "/file", "", Status::Ok, "10", ""),
            (
                Method::Get,
                "/file",
                "bytes=2-4",
                Status::PartialContent,
                "3",
                "234",
            ),
            (
                Method::Get,
                "/file",
                "bytes=20-",
                Status::RangeNotSatisfiable,
                "0",
                "",
            ),
            (Method::Head, "/", "", Status::Ok, "5", ""),
            (Method::Get, "/", "", Status::Ok, "5", "small"),
            (
                Method::Get,
                "/file",
                "bytes=-1",
                Status::PartialContent,
                "1",
                "9",
            ),
        ] {
            let mut request = Request::with_method_and_url(method, format!("{url}{path}"));
            if !range.is_empty() {
                request = request.header("Range", range);
            }
            request.write_to_stream(reader.get_mut(), true);
            let response = Response::read_from_reader(&mut reader, method).unwrap();
            assert_eq!(response.status, status);
            assert_eq!(response.headers.get("Content-Length"), Some(length));
            assert_eq!(response.headers.get("Connection"), Some("keep-alive"));
            assert_eq!(response.body, body.as_bytes());
        }
    }

    #[test]
    #[cfg(feature = "multi-threaded")]
    fn test_stalled_streams_do_not_block_other_requests() {
        // More than the socket buffers hold, for a server with a single worker
        let content = vec![7; 16 * 1024 * 1024];
        let (url, _file) = start_file_server("stalled", &content);
        let timeout = Duration::from_secs(5);
        let mut stalled = (0..3)
            .map(|_| {
                Request::get(format!("{url}/file"))
                    .fetch_stream(timeout)
                    .unwrap()
            })
            .collect::<Vec<_>>();

        let res = Request::get(format!("{url}/")).fetch_stream(timeout);
        assert_eq!(res.unwrap().content_length, Some(5));

        // The stalled streams continue when they are read again
        for stream in &mut stalled {
            let mut body = Vec::new();
            stream.read_to_end(&mut body).unwrap();
            assert!(body == content);
        }
    }

    #[test]
    #[cfg(feature = "multi-threaded")]
    fn test_truncated_stream_closes_connection() {
        let (url, _file) = start_file_server("truncated", b"");
        let mut res = Request::get(format!("{url}/truncated"))
            .fetch_stream(Duration::from_secs(5))
            .unwrap();
        let mut body = Vec::new();
        let err = res.read_to_end(&mut body).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(body, b"1234");
    }

    #[test]
    fn test_single_threaded_streams_on_own_thread() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        const LEN: u64 = 16 * 1024 * 1024;
        spawn_test_thread("test-single-threaded-stream-server", move || {
            serve_single_threaded(listener, |req| match req.url.path() {
                "/stream" => Response::with_stream(io::repeat(7), LEN),
                _ => Response::with_body("small"),
            });
        });

        let mut stream = Request::get(format!("http://{addr}/stream"))
            .fetch_stream(Duration::from_secs(5))
            .unwrap();
        let res = Request::get(format!("http://{addr}/")).fetch().unwrap();
        assert_eq!(res.body, b"small");
        assert_eq!(io::copy(&mut stream, &mut io::sink()).unwrap(), LEN);
    }

    #[test]
    #[cfg(feature = "cgi")]
    fn test_parse_cgi_get() {
        const CHILD_ENV: &str = "SMALL_HTTP_CGI_TEST_CHILD";

        if std::env::var_os(CHILD_ENV).is_some() {
            serve_cgi(|req| {
                assert_eq!(req.method.to_string(), "GET");
                assert_eq!(req.url.path(), "/test.txt");
                assert_eq!(req.url.query(), Some("x=1&y=2"));
                Response::with_status(Status::Ok)
            });
            return;
        }

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("test_parse_cgi_get")
            .env(CHILD_ENV, "1")
            .env("GATEWAY_INTERFACE", "CGI/1.1")
            .env("REQUEST_METHOD", "GET")
            .env("SERVER_PROTOCOL", "HTTP/1.1")
            .env("PATH_INFO", "/test.txt")
            .env("QUERY_STRING", "x=1&y=2")
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn test_various_methods() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        spawn_test_thread("test-method-server", move || {
            serve_single_threaded(listener, |req| {
                Response::with_status(Status::Ok).header("X-Method", req.method.to_string())
            });
        });

        for (req, expected_method) in [
            (Request::get(format!("http://{addr}/")), "GET"),
            (Request::post(format!("http://{addr}/")), "POST"),
            (Request::put(format!("http://{addr}/")), "PUT"),
            (Request::delete(format!("http://{addr}/")), "DELETE"),
            (Request::patch(format!("http://{addr}/")), "PATCH"),
        ] {
            let res = req.fetch().unwrap();
            assert_eq!(res.headers.get("X-Method").unwrap(), expected_method);
        }
    }

    #[test]
    fn test_various_status_codes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        spawn_test_thread("test-status-server", move || {
            serve_single_threaded(listener, |req| match req.url.path() {
                "/created" => Response::with_status(Status::Created),
                "/no-content" => Response::with_status(Status::NoContent),
                "/bad-request" => Response::with_status(Status::BadRequest),
                "/not-found" => Response::with_status(Status::NotFound),
                "/internal-server-error" => Response::with_status(Status::InternalServerError),
                _ => Response::with_status(Status::Ok),
            });
        });

        for (path, expected_status) in [
            ("/", Status::Ok),
            ("/created", Status::Created),
            ("/no-content", Status::NoContent),
            ("/bad-request", Status::BadRequest),
            ("/not-found", Status::NotFound),
            ("/internal-server-error", Status::InternalServerError),
        ] {
            let res = Request::get(format!("http://{addr}{path}"))
                .fetch()
                .unwrap();
            assert_eq!(res.status, expected_status);
        }
    }
}

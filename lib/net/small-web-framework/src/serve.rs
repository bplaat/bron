/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::net::{Ipv4Addr, TcpListener};

use small_router::Router;

/// Bind the HTTP server to the `SERVER_PORT` port of all interfaces, IPv6 and IPv4, 8080 by
/// default. For end-to-end tests `e2e` binds only to localhost, on a free port by default.
pub fn bind(e2e: bool) -> TcpListener {
    let port = env::var("SERVER_PORT").map_or(if e2e { 0 } else { 8080 }, |port| {
        port.parse::<u16>()
            .unwrap_or_else(|_| panic!("Invalid SERVER_PORT: {port}"))
    });
    if e2e {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))
    } else {
        small_http::bind_all_interfaces(port)
    }
    .unwrap_or_else(|err| panic!("Can't bind to port {port}: {err}"))
}

/// Serve the router on the listener of [`bind`]
pub fn serve<C: Clone + Send + Sync + 'static>(listener: TcpListener, router: Router<C>) {
    let addr = listener.local_addr().expect("Can't get server address");
    if addr.ip().is_loopback() {
        log::info!("Server is listening on: http://localhost:{}/", addr.port());
    } else if addr.ip().is_unspecified() {
        log::info!(
            "Server is listening on port {} of all interfaces",
            addr.port()
        );
    } else {
        log::info!("Server is listening on: http://{addr}/");
    }
    small_http::serve(listener, move |req| router.handle(req));
}

/// Whether the app runs as a CGI script, which handles one request per process
pub fn is_cgi() -> bool {
    env::var_os("GATEWAY_INTERFACE").is_some()
}

/// Handle the request of the CGI environment with the router
#[cfg(feature = "cgi")]
pub fn serve_cgi<C: Clone>(router: Router<C>) {
    small_http::serve_cgi(move |req| router.handle(req));
}

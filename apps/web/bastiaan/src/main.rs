/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use small_http::{Method, Request, Response, Status};

use crate::relay::{Config, Relay};

mod relay;

fn main() {
    let port = env::var("PORT").map_or(8080, |port| {
        port.parse::<u16>()
            .unwrap_or_else(|_| panic!("Invalid PORT: {port}"))
    });
    let dist = env::var_os("DIST_PATH").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist"),
        PathBuf::from,
    );
    let relay = Relay::new(Config::from_env());

    let listener = small_http::bind_all_interfaces(port)
        .unwrap_or_else(|err| panic!("Can't bind to port {port}: {err}"));
    println!(
        "Serving {} on port {port} of all interfaces",
        dist.display()
    );
    small_http::serve(listener, move |request| {
        if request.url.path() == "/relay" {
            relay.handler(request)
        } else {
            static_file(&dist, request)
        }
    });
}

// Vite's hashed assets never change. The home page is rendered on each request, and the remaining
// files are revalidated with their ETag or Last-Modified date. The disk chunks and snapshot are zstd
// already.
fn static_file(dist: &Path, request: &Request) -> Response {
    if request.method != Method::Get {
        return Response::with_status(Status::MethodNotAllowed);
    }
    let mut relative = request.url.path().trim_start_matches('/').to_string();
    if relative.is_empty() || relative.ends_with('/') {
        relative.push_str("index.html");
    }
    if relative
        .split('/')
        .any(|part| part.is_empty() || part.starts_with('.') || part.contains('\\'))
    {
        return Response::with_status(Status::NotFound);
    }
    let path = dist.join(&relative);
    if relative == "index.html" {
        let Ok(html) = fs::read_to_string(&path) else {
            return Response::with_status(Status::NotFound);
        };
        let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let age = today.year() - 2002 - i16::from(today.month() < 7);
        return Response::with_header("Cache-Control", "no-store")
            .header("Content-Type", "text/html; charset=utf-8")
            .body(html.replace("%AGE%", &age.to_string()));
    }
    let cache_control = if relative.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let content_type = mime_guess::from_path(&path).first_or_octet_stream();
    File::open(&path)
        .and_then(|file| Response::with_file(request, file, content_type.as_ref(), None))
        .map_or_else(
            |_| Response::with_status(Status::NotFound),
            |response| response.header("Cache-Control", cache_control),
        )
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The web app, which the server and desktop app both show.

use rust_embed::Embed;
use small_http::{Response, Status};

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

/// The file of the web app at a path, or its page for the paths that the web app handles itself
pub fn response(path: &str) -> Response {
    let mut path = path.trim_start_matches('/').to_string();
    if path.is_empty() || path.ends_with('/') {
        path += "index.html";
    }
    let Some(file) = WebAssets::get(&path).or_else(|| {
        path = "index.html".to_string();
        WebAssets::get(&path)
    }) else {
        return Response::with_status(Status::NotFound);
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Response::with_header("Content-Type", mime.to_string()).body(file.data)
}

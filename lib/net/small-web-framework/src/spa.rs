/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Result, anyhow};
use rust_embed::RustEmbed;
use small_http::{Request, Response};

/// The Content-Security-Policy of the served files, which only loads files of the app itself
pub const CSP: &str = concat!(
    "default-src 'self'; ",
    "script-src 'self'; ",
    "script-src-attr 'none'; ",
    "style-src 'self'; ",
    "style-src-attr 'none'; ",
    "img-src 'self' data:; ",
    "connect-src 'self'; ",
    "object-src 'none'; ",
    "frame-src 'none'; ",
    "frame-ancestors 'none'; ",
    "base-uri 'none'; ",
    "form-action 'self'; ",
    "worker-src 'none'",
);

/// Serve the embedded files of a single page app, with its `index.html` for paths that aren't a
/// file. Paths under `/api` go on to the routes.
pub fn spa_file_server<E: RustEmbed>(req: &Request) -> Result<Option<Response>> {
    spa_file_server_with_csp::<E>(req, CSP)
}

/// Serve the embedded files of a single page app like [`spa_file_server`], with another
/// Content-Security-Policy
pub fn spa_file_server_with_csp<E: RustEmbed>(
    req: &Request,
    csp: &'static str,
) -> Result<Option<Response>> {
    let path = req.url.path();
    if path.starts_with("/api") {
        return Ok(None);
    }
    if path == "/swagger-ui" {
        return Ok(Some(Response::with_redirect("/swagger-ui/index.html")));
    }

    let path = if path.ends_with('/') {
        format!("{path}index.html")
    } else {
        path.to_string()
    };
    let (path, file) = match E::get(path.trim_start_matches('/')) {
        Some(file) => (path, file),
        None => (
            "/index.html".to_string(),
            E::get("index.html")
                .ok_or_else(|| anyhow!("index.html not found in embedded assets"))?,
        ),
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Ok(Some(
        Response::with_header("Content-Type", mime.to_string())
            .header("Content-Security-Policy", csp)
            .body(file.data),
    ))
}

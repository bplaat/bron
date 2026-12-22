/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use rust_embed::Embed;
use small_http::{Request, Response};

use crate::Context;

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

const CSP_VALUE: &str = concat!(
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

pub(crate) fn spa_file_server_pre_layer(
    req: &Request,
    _: &mut Context,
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
    let (path, file) = match WebAssets::get(path.trim_start_matches('/')) {
        Some(file) => (path, file),
        None => (
            "/index.html".to_string(),
            WebAssets::get("index.html")
                .ok_or_else(|| anyhow::anyhow!("index.html not found in embedded assets"))?,
        ),
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Ok(Some(
        Response::with_header("Content-Type", mime.to_string())
            .header("Content-Security-Policy", CSP_VALUE)
            .body(file.data),
    ))
}

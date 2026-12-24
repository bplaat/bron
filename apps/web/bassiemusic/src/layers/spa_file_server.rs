/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bassiemusic_shared::web;
use small_http::{Request, Response};

use crate::context::Context;

const CSP_VALUE: &str = concat!(
    "default-src 'self'; ",
    "script-src 'self'; ",
    "script-src-attr 'none'; ",
    "style-src 'self'; ",
    "style-src-attr 'none'; ",
    "img-src 'self' data:; ",
    "media-src 'self' blob:; ",
    "connect-src 'self'; ",
    "object-src 'none'; ",
    "frame-src 'none'; ",
    "frame-ancestors 'none'; ",
    "base-uri 'self'; ",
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

    Ok(Some(
        web::response(path).header("Content-Security-Policy", CSP_VALUE),
    ))
}

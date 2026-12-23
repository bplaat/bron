/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use log::info;
use small_http::{Method, Request, Response, Status};

use crate::Context;
pub(crate) use crate::layers::spa_file_server::spa_file_server_pre_layer;

mod spa_file_server;

// MARK: Log layer
pub(crate) fn log_pre_layer(req: &Request, _: &mut Context) -> Result<Option<Response>> {
    info!("{} {}", req.method, req.url.path());
    Ok(None)
}

// MARK: CORS layer
pub(crate) fn cors_pre_layer(req: &Request, ctx: &mut Context) -> Result<Option<Response>> {
    if req.method == Method::Options && req.headers.get("Access-Control-Request-Method").is_some() {
        Ok(Some(
            Response::with_status(Status::NoContent)
                .header(
                    "Access-Control-Allow-Origin",
                    ctx.auth.server_origin.clone(),
                )
                .header(
                    "Access-Control-Allow-Methods",
                    "GET, POST, PUT, PATCH, DELETE, OPTIONS",
                )
                .header("Access-Control-Allow-Headers", "Authorization")
                .header("Access-Control-Max-Age", "86400"),
        ))
    } else {
        Ok(None)
    }
}

pub(crate) fn cors_post_layer(req: &Request, ctx: &Context, res: Response) -> Result<Response> {
    if !(req.method == Method::Options
        && req.headers.get("Access-Control-Request-Method").is_some())
    {
        Ok(res.header(
            "Access-Control-Allow-Origin",
            ctx.auth.server_origin.clone(),
        ))
    } else {
        Ok(res)
    }
}

// MARK: Security headers layer
pub(crate) fn security_headers_post_layer(
    req: &Request,
    _: &Context,
    mut res: Response,
) -> Result<Response> {
    let headers = &mut res.headers;
    for (name, value) in [
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        headers.insert(name.to_string(), value.to_string());
    }
    // API responses have private data, which no browser or proxy may keep
    if req.url.path().starts_with("/api") {
        headers.insert("Cache-Control".to_string(), "no-store".to_string());
    }
    Ok(res)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;

    #[test]
    fn test_security_headers() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        let res = router.handle(&Request::get("http://localhost/"));
        assert_eq!(res.headers.get("X-Frame-Options"), Some("DENY"));
        assert_eq!(res.headers.get("Cache-Control"), None);
    }

    #[test]
    fn test_cors() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(&Request::get("http://localhost/"));
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
    }

    #[test]
    fn test_cors_preflight() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(
            &Request::options("http://localhost/").header("Access-Control-Request-Method", "POST"),
        );
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
        assert_eq!(
            res.headers.get("Access-Control-Allow-Methods"),
            Some("GET, POST, PUT, PATCH, DELETE, OPTIONS")
        );
        assert_eq!(
            res.headers.get("Access-Control-Allow-Headers"),
            Some("Authorization")
        );
        assert_eq!(res.headers.get("Access-Control-Max-Age"), Some("86400"));
    }
}

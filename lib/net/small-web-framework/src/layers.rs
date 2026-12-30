/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Layers for every web app, add them with [`crate::RouterBuilderExt`]

use anyhow::Result;
use small_http::{Method, Request, Response, Status};

// MARK: Log layer
/// Log the method, path and response status of each request, failed requests are logged by the
/// error handler of the router
pub fn log_post_layer<C>(req: &Request, _: &C, res: Response) -> Result<Response> {
    log::info!("{} {} {}", req.method, req.url.path(), res.status);
    Ok(res)
}

// MARK: Security headers layer
/// Keep browsers from sniffing, framing and leaking the pages, and from keeping API responses
pub fn security_headers_post_layer<C>(req: &Request, _: &C, mut res: Response) -> Result<Response> {
    let headers = &mut res.headers;
    for (name, value) in [
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        headers.insert(name.to_string(), value.to_string());
    }
    // API responses have private data, which no browser or proxy may keep
    if req.url.path().starts_with("/api") && headers.get("Cache-Control").is_none() {
        headers.insert("Cache-Control".to_string(), "no-store".to_string());
    }
    Ok(res)
}

// MARK: CORS layers
const CORS_REQUEST_HEADER: &str = "Access-Control-Request-Method";

/// Answer CORS preflight requests from `origin`, which may be `*`
pub fn cors_pre_layer<C>(
    origin: impl Into<String>,
) -> impl Fn(&Request, &mut C) -> Result<Option<Response>> + Send + Sync + 'static {
    let origin = origin.into();
    move |req, _| {
        if !is_preflight(req) {
            return Ok(None);
        }
        Ok(Some(
            Response::with_status(Status::NoContent)
                .header("Access-Control-Allow-Origin", origin.clone())
                .header(
                    "Access-Control-Allow-Methods",
                    "GET, POST, PUT, PATCH, DELETE, OPTIONS",
                )
                .header(
                    "Access-Control-Allow-Headers",
                    "Authorization, Content-Type",
                )
                .header("Access-Control-Max-Age", "86400"),
        ))
    }
}

/// Allow `origin`, which may be `*`, to read the responses
pub fn cors_post_layer<C>(
    origin: impl Into<String>,
) -> impl Fn(&Request, &C, Response) -> Result<Response> + Send + Sync + 'static {
    let origin = origin.into();
    move |req, _, res| {
        if is_preflight(req) {
            return Ok(res);
        }
        Ok(res.header("Access-Control-Allow-Origin", origin.clone()))
    }
}

fn is_preflight(req: &Request) -> bool {
    req.method == Method::Options && req.headers.get(CORS_REQUEST_HEADER).is_some()
}

// MARK: CSRF layer
/// Stop changing API requests without the custom `header`, which other sites can't send. Use it
/// with session cookies, which browsers also send with requests from other sites.
pub fn csrf_pre_layer<C>(
    header: &'static str,
    value: &'static str,
) -> impl Fn(&Request, &mut C) -> Result<Option<Response>> + Send + Sync + 'static {
    move |req, _| {
        let changes = !matches!(req.method, Method::Get | Method::Head | Method::Options);
        if changes && req.url.path().starts_with("/api") && req.headers.get(header) != Some(value) {
            return Ok(Some(Response::with_status(Status::Forbidden)));
        }
        Ok(None)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use small_router::{Router, RouterBuilder};

    use super::*;
    use crate::RouterBuilderExt;

    fn router() -> Router<()> {
        RouterBuilder::new()
            .security_headers()
            .cors("*")
            .csrf("X-Requested-With", "Test")
            .get("/", |_, _| Ok(Response::new()))
            .get("/api", |_, _| Ok(Response::new()))
            .post("/api", |_, _| Ok(Response::new()))
            .build()
    }

    #[test]
    fn test_security_headers() {
        let res = router().handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        let res = router().handle(&Request::get("http://localhost/"));
        assert_eq!(res.headers.get("X-Frame-Options"), Some("DENY"));
        assert_eq!(res.headers.get("Referrer-Policy"), Some("no-referrer"));
        assert_eq!(res.headers.get("Cache-Control"), None);
    }

    #[test]
    fn test_cors() {
        let res = router().handle(&Request::get("http://localhost/"));
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));

        let res = router()
            .handle(&Request::options("http://localhost/").header(CORS_REQUEST_HEADER, "POST"));
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
        assert_eq!(
            res.headers.get("Access-Control-Allow-Methods"),
            Some("GET, POST, PUT, PATCH, DELETE, OPTIONS")
        );
        assert_eq!(
            res.headers.get("Access-Control-Allow-Headers"),
            Some("Authorization, Content-Type")
        );
        assert_eq!(res.headers.get("Access-Control-Max-Age"), Some("86400"));
    }

    #[test]
    fn test_csrf() {
        let res = router().handle(&Request::post("http://localhost/api"));
        assert_eq!(res.status, Status::Forbidden);
        let res = router()
            .handle(&Request::post("http://localhost/api").header("X-Requested-With", "Test"));
        assert_eq!(res.status, Status::Ok);
        let res = router().handle(&Request::get("http://localhost/api"));
        assert_eq!(res.status, Status::Ok);
    }
}

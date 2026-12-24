/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::error::Error;

use anyhow::Result;
use bassiemusic_shared::context::User;
use log::info;
use small_auth::UserRole;
use small_http::{Method, Request, Response, Status};

use crate::context::Context;
pub(crate) use crate::layers::spa_file_server::spa_file_server_pre_layer;

mod spa_file_server;

// MARK: Log layer
// Without the query of the url, which can have a media token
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

// MARK: Library user layer
/// Tell the library who the logged in user is
pub(crate) fn library_user_pre_layer(_: &Request, ctx: &mut Context) -> Result<Option<Response>> {
    let Some(user) = &ctx.auth.user else {
        return Ok(Some(Response::with_status(Status::Unauthorized)));
    };
    ctx.library.user = User {
        id: user.id,
        is_admin: user.role == UserRole::Admin,
    };
    Ok(None)
}

// MARK: Error handler
pub(crate) fn error_handler(req: &Request, _: &Context, error: &dyn Error) -> Response {
    // Also without the query of the url
    log::error!(
        "Handling request {} {}: {error}",
        req.method,
        req.url.path()
    );
    Response::with_status(Status::InternalServerError).body("500 Internal Server Error")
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
    // API responses have private data, which no browser or proxy may keep. The media routes set how
    // the browser of the user can cache them.
    if req.url.path().starts_with("/api") && !headers.contains_key("Cache-Control") {
        headers.insert("Cache-Control".to_string(), "no-store".to_string());
    }
    Ok(res)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::{context, library};

    #[test]
    fn test_security_headers() {
        let router = router(context(&library())).build();

        let res = router.handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        let res = router.handle(&Request::get("http://localhost/albums"));
        assert_eq!(res.headers.get("X-Frame-Options"), Some("DENY"));
        assert_eq!(res.headers.get("Cache-Control"), None);
        let csp = res.headers.get("Content-Security-Policy").unwrap();
        assert!(csp.contains("media-src 'self'") && csp.contains("img-src 'self' data:"));
    }

    #[test]
    fn test_cors() {
        let router = router(context(&library())).build();
        let res = router.handle(
            &Request::options("http://localhost/api/albums")
                .header("Access-Control-Request-Method", "GET"),
        );
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
        let res = router.handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
    }
}

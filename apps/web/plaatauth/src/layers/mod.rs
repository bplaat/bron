/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::{Method, Request, Response, Status};

use crate::Context;
pub(crate) use crate::layers::auth::{
    admin_required_pre_layer, auth_optional_pre_layer, auth_required_pre_layer, lookup_session,
};
pub(crate) use crate::layers::spa_file_server::spa_file_server_pre_layer;

mod auth;
mod spa_file_server;

/// Header the web app sends with every changing API request, other sites can't send it
pub(crate) const CSRF_HEADER: (&str, &str) = ("X-Requested-With", "PlaatAuth");

// MARK: Log layer
pub(crate) fn log_pre_layer(req: &Request, _: &mut Context) -> Result<Option<Response>> {
    log::info!("{} {}", req.method, req.url.path());
    Ok(None)
}

// MARK: Security headers layer
pub(crate) fn security_headers_post_layer(
    _: &Request,
    ctx: &Context,
    mut res: Response,
) -> Result<Response> {
    let headers = &mut res.headers;
    if headers.get("Cache-Control").is_none() {
        headers.insert("Cache-Control".to_string(), "no-store".to_string());
    }
    for (name, value) in [
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        // Keeps codes and tokens in URLs out of the Referer header of other sites
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Opener-Policy", "same-origin"),
    ] {
        headers.insert(name.to_string(), value.to_string());
    }
    if ctx.is_secure() {
        headers.insert(
            "Strict-Transport-Security".to_string(),
            "max-age=31536000".to_string(),
        );
    }
    Ok(res)
}

// MARK: CSRF layer
/// The session cookie is SameSite=Lax, changing API requests also need the custom CSRF header
pub(crate) fn csrf_pre_layer(req: &Request, _: &mut Context) -> Result<Option<Response>> {
    let changes = !matches!(req.method, Method::Get | Method::Head | Method::Options);
    if changes
        && req.url.path().starts_with("/api")
        && req.headers.get(CSRF_HEADER.0) != Some(CSRF_HEADER.1)
    {
        return Ok(Some(Response::with_status(Status::Forbidden)));
    }
    Ok(None)
}

// MARK: CORS layers
/// The cookieless OIDC endpoints can be called cross-origin by clients in the browser
fn is_oidc_path(req: &Request) -> bool {
    let path = req.url.path();
    path.starts_with("/oauth/") || path == "/.well-known/openid-configuration"
}

pub(crate) fn cors_pre_layer(req: &Request, _: &mut Context) -> Result<Option<Response>> {
    if req.method == Method::Options && is_oidc_path(req) {
        return Ok(Some(Response::with_status(Status::NoContent)));
    }
    Ok(None)
}

pub(crate) fn cors_post_layer(req: &Request, _: &Context, res: Response) -> Result<Response> {
    if !is_oidc_path(req) {
        return Ok(res);
    }
    Ok(res
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, POST")
        .header(
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type",
        ))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, session_cookie};

    #[test]
    fn test_security_headers() {
        let ctx = Context::with_test_database().unwrap();
        let res = router(ctx).handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        assert_eq!(res.headers.get("X-Frame-Options"), Some("DENY"));
        assert_eq!(res.headers.get("Referrer-Policy"), Some("no-referrer"));
        assert_eq!(res.headers.get("Strict-Transport-Security"), None);
    }

    #[test]
    fn test_csrf_header_required() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);

        let res = router.handle(
            &Request::post("http://localhost/api/auth/logout")
                .header("Cookie", session_cookie(&token))
                .header("Content-Type", "application/json")
                .body("{}"),
        );
        assert_eq!(res.status, Status::Forbidden);

        let res = router.handle(
            &Request::post("http://localhost/api/auth/logout")
                .header("Cookie", session_cookie(&token))
                .header(CSRF_HEADER.0, CSRF_HEADER.1)
                .header("Content-Type", "application/json")
                .body("{}"),
        );
        assert_eq!(res.status, Status::Ok);
    }
}

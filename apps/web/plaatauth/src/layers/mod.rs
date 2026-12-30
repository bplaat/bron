/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use rust_embed::Embed;
use small_http::{Method, Request, Response, Status};

use crate::Context;
pub(crate) use crate::layers::auth::{
    admin_required_pre_layer, auth_optional_pre_layer, auth_required_pre_layer, lookup_session,
};

mod auth;

/// The files of the web app
#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
pub(crate) struct WebAssets;

/// Header the web app sends with every changing API request, other sites can't send it
pub(crate) const CSRF_HEADER: (&str, &str) = ("X-Requested-With", "PlaatAuth");

// MARK: Security headers layer
/// The security headers on top of those of the framework, for the pages with codes and tokens
pub(crate) fn security_headers_post_layer(
    _: &Request,
    ctx: &Context,
    mut res: Response,
) -> Result<Response> {
    let headers = &mut res.headers;
    if headers.get("Cache-Control").is_none() {
        headers.insert("Cache-Control".to_string(), "no-store".to_string());
    }
    headers.insert(
        "Cross-Origin-Opener-Policy".to_string(),
        "same-origin".to_string(),
    );
    if ctx.is_secure() {
        headers.insert(
            "Strict-Transport-Security".to_string(),
            "max-age=31536000".to_string(),
        );
    }
    Ok(res)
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
        assert_eq!(
            res.headers.get("Cross-Origin-Opener-Policy"),
            Some("same-origin")
        );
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

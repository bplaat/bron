/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bassiemusic_shared::context::User;
use bassiemusic_shared::web::WebAssets;
use small_web_framework::auth::UserRole;
use small_web_framework::prelude::*;

use crate::context::Context;

/// The Content-Security-Policy of the framework, with the audio of the player
const CSP: &str = concat!(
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
    "base-uri 'none'; ",
    "form-action 'self'; ",
    "worker-src 'none'",
);

// MARK: SPA layer
/// Serve the web app, which also plays audio
pub(crate) fn spa_pre_layer(req: &Request, _: &mut Context) -> Result<Option<Response>> {
    Ok(small_web_framework::spa_file_server::<WebAssets>(req)?
        .map(|res| res.header("Content-Security-Policy", CSP)))
}

// MARK: Library user layer
/// Tell the library who the logged in user is
pub(crate) fn library_user_pre_layer(_: &Request, ctx: &mut Context) -> Result<Option<Response>> {
    let user = ctx.auth.require_user()?;
    ctx.library.user = User {
        id: user.id,
        is_admin: user.role == UserRole::Admin,
    };
    Ok(None)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::router;
    use crate::test_utils::{context, library};

    #[test]
    fn test_web_app() {
        let router = router(context(&library()));
        let res = router.handle(&Request::get("http://localhost/albums"));
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.headers.get("X-Frame-Options"), Some("DENY"));
        assert_eq!(res.headers.get("Cache-Control"), None);
        let csp = res.headers.get("Content-Security-Policy").unwrap();
        assert!(csp.contains("media-src 'self' blob:") && csp.contains("img-src 'self' data:"));

        let res = router.handle(&Request::get("http://localhost/api"));
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        assert_eq!(res.headers.get("Content-Security-Policy"), None);
    }
}

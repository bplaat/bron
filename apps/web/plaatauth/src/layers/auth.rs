/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use jiff::Timestamp;
use small_http::{Request, Response, Status};

use crate::Context;
use crate::cookies::{get_cookie, session_cookie_name};
use crate::crypto::hash_token;
use crate::models::{Session, User, UserRole};

// MARK: Layers
pub(crate) fn auth_optional_pre_layer(
    req: &Request,
    ctx: &mut Context,
) -> Result<Option<Response>> {
    if let Some((session, user)) = lookup_session(req, ctx)? {
        ctx.auth_session = Some(session);
        ctx.auth_user = Some(user);
    }
    Ok(None)
}

pub(crate) fn auth_required_pre_layer(
    req: &Request,
    ctx: &mut Context,
) -> Result<Option<Response>> {
    if ctx.auth_user.is_some() {
        return Ok(None);
    }
    match lookup_session(req, ctx)? {
        Some((session, user)) => {
            ctx.auth_session = Some(session);
            ctx.auth_user = Some(user);
            Ok(None)
        }
        None => Ok(Some(Response::with_status(Status::Unauthorized))),
    }
}

pub(crate) fn admin_required_pre_layer(_: &Request, ctx: &mut Context) -> Result<Option<Response>> {
    match &ctx.auth_user {
        Some(user) if user.role == UserRole::Admin => Ok(None),
        Some(_) => Ok(Some(Response::with_status(Status::Forbidden))),
        None => Ok(Some(Response::with_status(Status::Unauthorized))),
    }
}

// MARK: Utils
/// The valid session of the session cookie and its active user, extending a session that is
/// about to expire
pub(crate) fn lookup_session(req: &Request, ctx: &Context) -> Result<Option<(Session, User)>> {
    let Some(token) = get_cookie(req, session_cookie_name(ctx.is_secure())) else {
        return Ok(None);
    };
    let db = &ctx.database;
    let Some(session) = db
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE token_hash = ? AND expires_at > ? LIMIT 1",
                Session::columns()
            ),
            (hash_token(token), Timestamp::now()),
        )?
        .next()
        .transpose()?
    else {
        return Ok(None);
    };
    let Some(user) = db
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE id = ? AND active = 1 LIMIT 1",
                User::columns()
            ),
            session.user_id,
        )?
        .next()
        .transpose()?
    else {
        return Ok(None);
    };

    Ok(Some((session, user)))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::context::DatabaseHelpers;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, session_cookie};

    #[test]
    fn test_unauthed() {
        let ctx = Context::with_test_database().unwrap();
        let res = router(ctx).handle(&Request::get("http://localhost/api/auth/session"));
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_authed_and_disabled_user() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let req = Request::get("http://localhost/api/auth/session")
            .header("Cookie", session_cookie(&token));
        assert_eq!(router.handle(&req).status, Status::Ok);

        ctx.database
            .execute("UPDATE users SET active = 0 WHERE id = ?", user.id)
            .unwrap();
        assert_eq!(router.handle(&req).status, Status::Unauthorized);
    }

    #[test]
    fn test_raw_token_hash_is_not_a_session() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let req = Request::get("http://localhost/api/auth/session")
            .header("Cookie", session_cookie(&hash_token(&token)));
        assert_eq!(router.handle(&req).status, Status::Unauthorized);
    }

    #[test]
    fn test_expired_session() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, _) = create_test_user_with_session(&ctx);
        let token = "expired-session-token";
        ctx.database
            .insert_session(&Session {
                user_id: user.id,
                token_hash: hash_token(token),
                expires_at: Timestamp::now() - std::time::Duration::from_secs(1),
                ..Default::default()
            })
            .unwrap();
        let res = router.handle(
            &Request::get("http://localhost/api/auth/session")
                .header("Cookie", session_cookie(token)),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }
}

/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use small_http::{Method, Request, Response, Status};

use crate::auth::consts::OIDC_SESSION_CHECK_INTERVAL_SECONDS;
use crate::auth::controllers::auth::sync_user_role;
use crate::auth::crypto::hash_token;
use crate::auth::models::session::Session;
use crate::auth::models::user::User;
use crate::auth::oidc::OidcClient;
use crate::auth::{Auth, HasAuth};

// MARK: Auth optional
/// Set the user of the request when it has a valid session token
pub fn auth_optional_pre_layer<C: HasAuth>(req: &Request, ctx: &mut C) -> Result<Option<Response>> {
    set_user(req, ctx)?;
    Ok(None)
}

// MARK: Auth required
/// Set the user of the request, stops requests without a valid session token
pub fn auth_required_pre_layer<C: HasAuth>(req: &Request, ctx: &mut C) -> Result<Option<Response>> {
    // The optional layer before it may have set the user already
    if ctx.auth().user.is_none() && !set_user(req, ctx)? {
        return Ok(Some(Response::with_status(Status::Unauthorized)));
    }
    Ok(None)
}

// MARK: Utils
/// Header the web app sends with every API request. Other sites can't send it, so a changing
/// request that logs in with the session cookie, which browsers send for any site, needs it.
pub const CSRF_HEADER: &str = "X-Requested-With";

/// The session token of the request, of its bearer token or else its session cookie
fn session_token(req: &Request, auth: &Auth) -> Option<String> {
    if let Some(token) = req
        .headers
        .get("Authorization")
        .and_then(|authorization| authorization.strip_prefix("Bearer "))
    {
        return Some(token.trim().to_string());
    }
    let changes = !matches!(req.method, Method::Get | Method::Head | Method::Options);
    if changes && req.headers.get(CSRF_HEADER).is_none() {
        return None;
    }
    req.cookie(&auth.session_cookie_name()?).map(str::to_string)
}

/// Set the session and user of the session token of the request, returns whether it is valid
fn set_user<C: HasAuth>(req: &Request, ctx: &mut C) -> Result<bool> {
    let Some(token) = session_token(req, ctx.auth()) else {
        return Ok(false);
    };
    let Some((session, user)) = lookup_session_and_user(&token, ctx.auth())? else {
        return Ok(false);
    };
    let auth = ctx.auth_mut();
    auth.session = Some(session);
    auth.user = Some(user);
    Ok(true)
}

fn lookup_session_and_user(token: &str, auth: &Auth) -> Result<Option<(Session, User)>> {
    let Some(session) = auth.database.query_first::<Session>(
        format!(
            "SELECT {} FROM sessions WHERE token_hash = ? AND expires_at > ? LIMIT 1",
            Session::columns()
        ),
        (hash_token(token), Timestamp::now()),
    )?
    else {
        return Ok(None);
    };

    let Some(mut user) = auth.database.query_first::<User>(
        format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
        session.user_id,
    )?
    else {
        return Ok(None);
    };

    // Sessions with a refresh token of the OIDC provider are checked with it once per interval
    if let Some(oidc) = &auth.auth_config.oidc
        && let Some(refresh_token) = &session.oidc_refresh_token
        && session.oidc_checked_at.is_none_or(|checked_at| {
            checked_at + Duration::from_secs(OIDC_SESSION_CHECK_INTERVAL_SECONDS)
                <= Timestamp::now()
        })
        && !check_oidc_session(auth, oidc, &session, refresh_token, &mut user)?
    {
        return Ok(None);
    }

    Ok(Some((session, user)))
}

/// Check a session with the OIDC provider and apply the role it gives, returns whether the
/// session stays valid. When the provider can't be reached the session stays valid.
fn check_oidc_session(
    auth: &Auth,
    oidc: &OidcClient,
    session: &Session,
    refresh_token: &str,
    user: &mut User,
) -> Result<bool> {
    // Claim the check, so concurrent requests don't use the refresh token twice, which the
    // provider sees as a stolen token
    let now = Timestamp::now();
    let claimed = auth.database.execute(
        "UPDATE sessions SET oidc_checked_at = ? WHERE id = ? AND oidc_checked_at IS ?",
        (now, session.id, session.oidc_checked_at),
    )?;
    if claimed.affected_rows == 0 {
        return Ok(true);
    }

    let end_session = |reason: &str| -> Result<bool> {
        log::info!("Ended a session of {}: {reason}", user.email);
        auth.database.execute(
            "UPDATE sessions SET expires_at = ?, updated_at = ? WHERE id = ?",
            (now, now, session.id),
        )?;
        Ok(false)
    };
    let tokens = match oidc.refresh(refresh_token) {
        Ok(Some(tokens)) => tokens,
        Ok(None) => return end_session("the OIDC provider revoked it"),
        Err(err) => {
            log::warn!("Can't check the OIDC session of {}: {err:#}", user.email);
            return Ok(true);
        }
    };
    if let Some(refresh_token) = &tokens.refresh_token {
        auth.database.execute(
            "UPDATE sessions SET oidc_refresh_token = ? WHERE id = ?",
            (refresh_token.clone(), session.id),
        )?;
    }
    let identity = match oidc.user_info(&tokens.access_token) {
        Ok(identity) => identity,
        Err(err) => {
            log::warn!("Can't check the OIDC session of {}: {err:#}", user.email);
            return Ok(true);
        }
    };
    if user.oidc_subject.as_ref() != Some(&identity.subject) {
        return end_session("the OIDC provider names another user");
    }
    if let Some(role) = oidc.synced_role(&identity)
        && sync_user_role(auth, user, role)?
    {
        return Ok(false); // Demoted users log in again
    }
    Ok(true)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use uuid::Uuid;

    use super::*;
    use crate::auth::models::user::UserRole;
    use crate::auth::oidc::AuthConfig;
    use crate::auth::oidc::tests::test_oidc_client_with_provider;
    use crate::auth::test_utils::{create_test_user_with_session_and_role, router};

    #[test]
    fn test_unauthed() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());

        let res = router.handle(&Request::with_url("http://localhost/api/auth/validate"));
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_authed() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());

        // Create a test user and session
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        // Add Authorization header to request
        let req = Request::with_url("http://localhost/api/auth/validate").bearer_auth(&token);
        let res = router.handle(&req);
        assert_eq!(res.status, Status::Ok);
    }

    /// A fake OIDC provider, refresh token `valid` gives the user `subject` in `groups`
    fn fake_provider(groups: &'static [&'static str]) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let token_requests = Arc::new(AtomicUsize::new(0));
        let counter = token_requests.clone();
        std::thread::spawn(move || {
            small_http::serve_single_threaded(listener, move |req| match req.url.path() {
                "/token" => {
                    counter.fetch_add(1, Ordering::Relaxed);
                    let form = serde_urlencoded::from_bytes::<HashMap<String, String>>(
                        req.body.as_deref().unwrap_or_default(),
                    )
                    .unwrap();
                    if form.get("refresh_token").map(String::as_str) == Some("valid") {
                        Response::with_json(serde_json::json!({
                            "access_token": "access",
                            "token_type": "Bearer",
                            "refresh_token": "rotated",
                        }))
                    } else {
                        Response::with_status(Status::BadRequest)
                            .json(serde_json::json!({ "error": "invalid_grant" }))
                    }
                }
                "/userinfo" => Response::with_json(serde_json::json!({
                    "sub": "subject",
                    "groups": groups,
                })),
                _ => Response::with_status(Status::NotFound),
            });
        });
        (origin, token_requests)
    }

    /// A context with the OIDC provider and a session of its user with a refresh token
    fn oidc_session(provider: &str, role: UserRole, refresh_token: &str) -> (Auth, Session) {
        let mut oidc = test_oidc_client_with_provider(provider);
        oidc.admin_group = Some("admins".to_string());
        let ctx = Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled: false,
                oidc: Some(oidc),
            }),
            ..Auth::with_test_database()
        };
        let user = User {
            email: "oidc@example.com".to_string(),
            oidc_subject: Some("subject".to_string()),
            role,
            ..Default::default()
        };
        ctx.insert_user(user.clone()).unwrap();
        let session = Session {
            user_id: user.id,
            token_hash: hash_token("oidc-token"),
            oidc_refresh_token: Some(refresh_token.to_string()),
            expires_at: Timestamp::now() + Duration::from_secs(60 * 60),
            ..Default::default()
        };
        ctx.insert_session(session.clone()).unwrap();
        (ctx, session)
    }

    fn validate(ctx: &Auth) -> Status {
        router(ctx.clone())
            .handle(
                &Request::with_url("http://localhost/api/auth/validate").bearer_auth("oidc-token"),
            )
            .status
    }

    fn stored_session(ctx: &Auth, id: Uuid) -> Session {
        ctx.database
            .query_first::<Session>(
                format!("SELECT {} FROM sessions WHERE id = ?", Session::columns()),
                id,
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn test_oidc_session_check_syncs_role_and_rotates_token() {
        let (provider, token_requests) = fake_provider(&["admins"]);
        let (ctx, session) = oidc_session(&provider, UserRole::Normal, "valid");

        assert_eq!(validate(&ctx), Status::Ok);
        let role = ctx
            .database
            .query_some::<UserRole>("SELECT role FROM users WHERE id = ?", session.user_id)
            .unwrap();
        assert_eq!(role, UserRole::Admin);
        let stored = stored_session(&ctx, session.id);
        assert_eq!(stored.oidc_refresh_token.as_deref(), Some("rotated"));
        assert!(stored.oidc_checked_at.is_some());

        // The next check is a day later
        assert_eq!(validate(&ctx), Status::Ok);
        assert_eq!(token_requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn test_oidc_session_check_ends_revoked_and_demoted_sessions() {
        let (provider, _) = fake_provider(&[]);
        let (ctx, session) = oidc_session(&provider, UserRole::Normal, "revoked");
        assert_eq!(validate(&ctx), Status::Unauthorized);
        assert!(stored_session(&ctx, session.id).expires_at <= Timestamp::now());

        let (ctx, _) = oidc_session(&provider, UserRole::Admin, "valid");
        assert_eq!(validate(&ctx), Status::Unauthorized);
        assert_eq!(validate(&ctx), Status::Unauthorized);
    }

    #[test]
    fn test_oidc_session_stays_valid_when_provider_is_down() {
        let provider = {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let (ctx, session) = oidc_session(&provider, UserRole::Normal, "valid");
        assert_eq!(validate(&ctx), Status::Ok);
        assert_eq!(
            stored_session(&ctx, session.id)
                .oidc_refresh_token
                .as_deref(),
            Some("valid")
        );
    }

    #[test]
    fn test_database_error_returns_internal_server_error() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        ctx.database
            .execute("DROP TABLE sessions", ())
            .expect("Can't remove sessions table");

        let req = Request::with_url("http://localhost/api/auth/validate").bearer_auth("test-token");
        let res = router.handle(&req);

        assert_eq!(res.status, Status::InternalServerError);
    }
}

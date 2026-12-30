/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;
use std::time::Duration;

use from_derive::FromStruct;
use jiff::Timestamp;
use simple_useragent::UserAgentParser;
use small_web_framework::auth::password_reset;
use small_web_framework::prelude::*;
use small_web_framework::{RequestExt, field_error};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::api;
use crate::consts::{SESSION_EXPIRY_SECONDS, UNUSABLE_PASSWORD_HASH};
use crate::context::{Context, DatabaseHelpers};
use crate::controllers::client_ip;
use crate::controllers::oidc::post_logout_redirect;
use crate::cookies::{clear_cookie, session_cookie_name, set_cookie, with_cookie};
use crate::crypto::{hash_token, password_hash, password_verify, random_token};
use crate::mfa::{use_recovery_code, verify_totp};
use crate::models::app::find_app;
use crate::models::event::log_event;
use crate::models::{EventKind, Session, User};
use crate::rate_limit::{IP_ATTEMPTS, mfa_key};

static USER_AGENT_PARSER: LazyLock<UserAgentParser> = LazyLock::new(UserAgentParser::new);
static DUMMY_PASSWORD_HASH: LazyLock<String> =
    LazyLock::new(|| password_hash("invalid account password"));

// MARK: Config
pub(crate) fn auth_config(_: &Request, ctx: &Context) -> Result<Response> {
    Ok(Response::with_json(api::AuthConfigResponse {
        password_reset_enabled: ctx.mailer.is_enabled(),
    }))
}

// MARK: Login
#[derive(Validate, FromStruct)]
#[from_struct(api::LoginBody, only_from)]
struct LoginBody {
    #[validate(length(min = 1, max = 255))]
    login: String,
    #[validate(length(min = 1, max = 128))]
    password: Zeroizing<String>,
}

pub(crate) fn auth_login(req: &Request, ctx: &Context) -> Result<Response> {
    let body: LoginBody = req.validated_body::<api::LoginBody, _>()?;
    let ip_address = client_ip(req, ctx);

    // Limit the attempts per IP address and IPv6 network before checking anything. There is no
    // limit per account, as anybody could then lock out any user, guessing is slowed by PBKDF2
    // and stopped by MFA
    if !ctx.rate_limiter.hit_ip(IP_ATTEMPTS, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Find the user by username or email, unknown users and users without a
    // password take as long as wrong passwords
    let user = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE username = ?1 OR email = ?1 LIMIT 1",
            User::columns()
        ),
        body.login.clone(),
    )?;
    let valid = match &user {
        Some(user) if user.password != UNUSABLE_PASSWORD_HASH => {
            password_verify(&body.password, &user.password)
        }
        _ => {
            password_verify(&body.password, &DUMMY_PASSWORD_HASH);
            false
        }
    };
    let user = match user {
        Some(user) if valid && user.active => user,
        user => {
            // A login that matches no user is not stored, it can be a password typed in the
            // wrong field
            let user_id = user.map(|user| user.id);
            log_event(
                &ctx.database,
                EventKind::LoginFailed,
                user_id,
                None,
                &ip_address,
                user_id.map(|_| body.login),
            )?;
            return Ok(Response::with_status(Status::Unauthorized));
        }
    };

    // Users with TOTP finish the login with a code, the codes are rate limited per user
    ctx.rate_limiter.forgive_ip(IP_ATTEMPTS, &ip_address);
    if user.totp_secret.is_some() {
        return Ok(Response::with_json(api::LoginResponse {
            user: None,
            mfa_token: Some(ctx.mfa_logins.insert(user.id)),
        }));
    }

    login_response(req, ctx, user, false, &ip_address)
}

#[derive(Validate, FromStruct)]
#[from_struct(api::LoginMfaBody, only_from)]
struct LoginMfaBody {
    #[validate(length(min = 1, max = 64))]
    mfa_token: String,
    #[validate(length(min = 1, max = 32))]
    code: Zeroizing<String>,
}

pub(crate) fn auth_login_mfa(req: &Request, ctx: &Context) -> Result<Response> {
    let body: LoginMfaBody = req.validated_body::<api::LoginMfaBody, _>()?;
    let ip_address = client_ip(req, ctx);
    if !ctx.rate_limiter.hit_ip(IP_ATTEMPTS, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    let Some(user_id) = ctx.mfa_logins.attempt(&body.mfa_token) else {
        return Ok(Response::with_status(Status::Unauthorized));
    };
    if !ctx.rate_limiter.hit(&mfa_key(user_id)) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }
    let Some(user) = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE id = ? AND active = 1 LIMIT 1",
            User::columns()
        ),
        user_id,
    )?
    else {
        return Ok(Response::with_status(Status::Unauthorized));
    };
    let Some(secret) = &user.totp_secret else {
        return Ok(Response::with_status(Status::Unauthorized));
    };

    if !check_second_factor(ctx, &user, secret, &body.code, &ip_address)? {
        log_event(
            &ctx.database,
            EventKind::MfaFailed,
            Some(user.id),
            None,
            &ip_address,
            None,
        )?;
        return Ok(Response::with_status(Status::Unauthorized));
    }
    ctx.mfa_logins.remove(&body.mfa_token);
    ctx.rate_limiter.forgive_ip(IP_ATTEMPTS, &ip_address);
    ctx.rate_limiter.clear(&mfa_key(user.id));
    login_response(req, ctx, user, true, &ip_address)
}

/// Check a TOTP code, which works once, or else use a recovery code
fn check_second_factor(
    ctx: &Context,
    user: &User,
    secret: &str,
    code: &str,
    ip_address: &str,
) -> Result<bool> {
    let now = Timestamp::now().as_second() as u64;
    if let Some(step) = verify_totp(secret, code, user.totp_last_step, now) {
        // Only one request can claim a time step
        let claimed = ctx.database.execute(
            "UPDATE users SET totp_last_step = ?1 WHERE id = ?2 AND (totp_last_step IS NULL OR totp_last_step < ?1)",
            (step, user.id),
        )?;
        return Ok(claimed.affected_rows == 1);
    }
    if code.trim().len() > 6 && use_recovery_code(&ctx.database, user.id, code)? {
        log_event(
            &ctx.database,
            EventKind::RecoveryCodeUsed,
            Some(user.id),
            None,
            ip_address,
            None,
        )?;
        return Ok(true);
    }
    Ok(false)
}

/// Create a session for a logged in user and set its cookie
fn login_response(
    req: &Request,
    ctx: &Context,
    user: User,
    mfa: bool,
    ip_address: &str,
) -> Result<Response> {
    let (_, cookie) = create_session(req, ctx, &user, mfa)?;
    log_event(
        &ctx.database,
        EventKind::Login,
        Some(user.id),
        None,
        ip_address,
        None,
    )?;
    Ok(with_cookie(
        Response::with_json(api::LoginResponse {
            user: Some(user.into()),
            mfa_token: None,
        }),
        cookie,
    ))
}

/// Create a new session for the user, returns it with its Set-Cookie value
pub(crate) fn create_session(
    req: &Request,
    ctx: &Context,
    user: &User,
    mfa: bool,
) -> Result<(Session, String)> {
    let token = random_token();
    let (client_name, client_version, client_os) = match req.headers.get("User-Agent") {
        Some(user_agent) => {
            let user_agent = USER_AGENT_PARSER.parse(user_agent);
            (
                Some(user_agent.client.family),
                user_agent.client.version,
                Some(user_agent.os.family),
            )
        }
        None => (None, None, None),
    };
    let session = Session {
        user_id: user.id,
        token_hash: hash_token(&token),
        ip_address: client_ip(req, ctx),
        client_name,
        client_version,
        client_os,
        mfa,
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    ctx.database.insert_session(&session)?;
    let cookie = set_cookie(
        session_cookie_name(ctx.is_secure()),
        &token,
        SESSION_EXPIRY_SECONDS,
        ctx.is_secure(),
    );
    Ok((session, cookie))
}

// MARK: Email verification
#[derive(Validate, FromStruct)]
#[from_struct(api::VerifyEmailBody, only_from)]
struct VerifyEmailBody {
    #[validate(length(min = 1, max = 128))]
    token: String,
}

/// Verify the address a link was sent to, the link itself proves access to the mailbox
pub(crate) fn auth_verify_email(req: &Request, ctx: &Context) -> Result<Response> {
    let body: VerifyEmailBody = req.validated_body::<api::VerifyEmailBody, _>()?;
    let Some((user_id, email)) = ctx
        .database
        .query_first::<(Uuid, String)>(
            "SELECT user_id, email FROM email_verifications WHERE token_hash = ? AND expires_at > ? LIMIT 1",
            (hash_token(&body.token), Timestamp::now()),
        )?
    else {
        return Err(field_error("token", "link_invalid").into());
    };
    ctx.database
        .execute("DELETE FROM email_verifications WHERE user_id = ?", user_id)?;
    // The link verifies the current address or changes to a new one, unless another user took
    // that address since it was sent
    let taken = ctx.database.query_some::<bool>(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id != ?1 AND (email = ?2 OR username = ?2))",
        (user_id, email.clone()),
    )?;
    if taken {
        return Err(field_error("token", "taken").into());
    }
    let now = Timestamp::now();
    ctx.database.execute(
        "UPDATE users SET email = ?, email_verified_at = ?, updated_at = ? WHERE id = ?",
        (email.clone(), now, now, user_id),
    )?;
    // Links mailed to the old address must stop working
    password_reset::revoke(&ctx.database, user_id)?;
    log_event(
        &ctx.database,
        EventKind::EmailVerified,
        Some(user_id),
        None,
        &client_ip(req, ctx),
        Some(email),
    )?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Session
pub(crate) fn auth_session(_: &Request, ctx: &Context) -> Result<Response> {
    let (user, session) = ctx.require_auth()?;
    Ok(Response::with_json(api::SessionResponse {
        user: user.clone().into(),
        session: session.clone().into(),
        mail_enabled: ctx.mailer.is_enabled(),
    }))
}

#[derive(Default, Validate, FromStruct)]
#[from_struct(api::LogoutBody, only_from)]
struct LogoutBody {
    #[validate(length(max = 128))]
    client_id: Option<String>,
    #[validate(length(max = 2048))]
    post_logout_redirect_uri: Option<String>,
    #[validate(length(max = 512))]
    state: Option<String>,
}

pub(crate) fn auth_logout(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, session) = ctx.require_auth()?;
    let body = if req.body.as_ref().is_none_or(Vec::is_empty) {
        LogoutBody::default()
    } else {
        req.validated_body::<api::LogoutBody, LogoutBody>()?
    };

    // Ending the session also ends its forward auth sessions
    ctx.database
        .execute("DELETE FROM sessions WHERE id = ?", session.id)?;
    log_event(
        &ctx.database,
        EventKind::Logout,
        Some(user.id),
        None,
        &client_ip(req, ctx),
        None,
    )?;

    Ok(with_cookie(
        Response::with_json(api::LogoutResponse {
            redirect_url: logout_redirect(ctx, &body)?,
        }),
        clear_cookie(session_cookie_name(ctx.is_secure()), ctx.is_secure()),
    ))
}

/// The URL to return to after an RP-initiated logout of an app
fn logout_redirect(ctx: &Context, body: &LogoutBody) -> Result<Option<String>> {
    let (Some(client_id), Some(uri)) = (&body.client_id, &body.post_logout_redirect_uri) else {
        return Ok(None);
    };
    let app = find_app(&ctx.database, "client_id = ?", client_id.clone())?;
    Ok(app.and_then(|app| post_logout_redirect(&app, uri, body.state.as_deref())))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::CSRF_HEADER;
    use crate::router;
    use crate::test_utils::*;

    fn login(router: &Router<Context>, login: &str, password: &str) -> Response {
        router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header(CSRF_HEADER.0, CSRF_HEADER.1)
                .header("Content-Type", "application/json")
                .body(serde_json::json!({ "login": login, "password": password }).to_string()),
        )
    }

    fn login_mfa(router: &Router<Context>, token: &str, code: &str) -> Response {
        router.handle(
            &Request::post("http://localhost/api/auth/login/mfa")
                .header(CSRF_HEADER.0, CSRF_HEADER.1)
                .header("Content-Type", "application/json")
                .body(serde_json::json!({ "mfaToken": token, "code": code }).to_string()),
        )
    }

    #[test]
    fn test_login_with_username_and_email() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "alice");

        for login_value in ["alice", "ALICE", "alice@example.com"] {
            let res = login(&router, login_value, TEST_PASSWORD);
            assert_eq!(res.status, Status::Ok, "login {login_value}");
            let cookie = res.headers.get("Set-Cookie").unwrap();
            assert!(cookie.starts_with("plaatauth_session="));
            assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"));
            let body = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
            assert_eq!(body.user.unwrap().id, user.id);
        }
    }

    #[test]
    fn test_login_wrong_password_unknown_and_disabled_user() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "bob");
        assert_eq!(
            login(&router, "bob", "wrong-password").status,
            Status::Unauthorized
        );
        assert_eq!(
            login(&router, "nobody", TEST_PASSWORD).status,
            Status::Unauthorized
        );
        ctx.database
            .execute("UPDATE users SET active = 0 WHERE id = ?", user.id)
            .unwrap();
        assert_eq!(
            login(&router, "bob", TEST_PASSWORD).status,
            Status::Unauthorized
        );
        let failed = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM events WHERE kind = 1", ())
            .unwrap();
        assert_eq!(failed, 3);
        let details = ctx
            .database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM events WHERE kind = 1 AND detail IS NOT NULL",
                (),
            )
            .unwrap();
        assert_eq!(details, 2, "the login of an unknown user is not stored");
    }

    #[test]
    fn test_login_rate_limit_per_ip() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        insert_test_user(&ctx, "carol");
        for _ in 0..small_web_framework::auth::RateLimiter::MAX_ATTEMPTS {
            assert_eq!(
                login(&router, "carol", "wrong-password").status,
                Status::Unauthorized
            );
        }
        // Even the right password is refused now
        assert_eq!(
            login(&router, "carol", TEST_PASSWORD).status,
            Status::TooManyRequests
        );
    }

    #[test]
    fn test_login_with_totp_and_recovery_code() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "dave");
        ctx.database
            .execute(
                "UPDATE users SET totp_secret = ? WHERE id = ?",
                (TEST_TOTP_SECRET.to_string(), user.id),
            )
            .unwrap();
        let codes = crate::mfa::replace_recovery_codes(&ctx.database, user.id).unwrap();

        // Password alone gives no session
        let res = login(&router, "dave", TEST_PASSWORD);
        assert_eq!(res.status, Status::Ok);
        assert!(res.headers.get("Set-Cookie").is_none());
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .mfa_token
            .unwrap();

        assert_eq!(
            login_mfa(&router, &token, "000000").status,
            Status::Unauthorized
        );
        let res = login_mfa(&router, &token, &current_totp_code(TEST_TOTP_SECRET));
        assert_eq!(res.status, Status::Ok);
        assert!(res.headers.get("Set-Cookie").is_some());
        // The token is used up and the code can't be used again
        assert_eq!(
            login_mfa(&router, &token, &current_totp_code(TEST_TOTP_SECRET)).status,
            Status::Unauthorized
        );
        let res = login(&router, "dave", TEST_PASSWORD);
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .mfa_token
            .unwrap();
        assert_eq!(
            login_mfa(&router, &token, &current_totp_code(TEST_TOTP_SECRET)).status,
            Status::Unauthorized
        );

        // A recovery code works once
        assert_eq!(login_mfa(&router, &token, &codes[0]).status, Status::Ok);
        let res = login(&router, "dave", TEST_PASSWORD);
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .mfa_token
            .unwrap();
        assert_eq!(
            login_mfa(&router, &token, &codes[0]).status,
            Status::Unauthorized
        );
    }

    #[test]
    fn test_logout_ends_session_and_checks_redirect() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let logout = |token: &str, uri: &str| {
            router.handle(
                &Request::post("http://localhost/api/auth/logout")
                    .header("Cookie", session_cookie(token))
                    .header(CSRF_HEADER.0, CSRF_HEADER.1)
                    .header("Content-Type", "application/json")
                    .body(
                        serde_json::json!({ "clientId": client.client_id, "postLogoutRedirectUri": uri, "state": "s 1" })
                            .to_string(),
                    ),
            )
        };

        let (_, token) = create_test_user_with_session(&ctx);
        let res = logout(&token, "https://notes.example.com/logged-out");
        assert_eq!(res.status, Status::Ok);
        let body = serde_json::from_slice::<api::LogoutResponse>(&res.body).unwrap();
        assert_eq!(
            body.redirect_url.as_deref(),
            Some("https://notes.example.com/logged-out?state=s+1")
        );
        let res = router.handle(
            &Request::get("http://localhost/api/auth/session")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::Unauthorized);

        let (_, token) = create_test_user_with_session(&ctx);
        let res = logout(&token, "https://evil.example.com/");
        let body = serde_json::from_slice::<api::LogoutResponse>(&res.body).unwrap();
        assert_eq!(body.redirect_url, None);
    }
}

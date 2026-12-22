/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use base64::prelude::*;
use bsql::execute_args;
use from_derive::FromStruct;
use jiff::Timestamp;
use serde::Deserialize;
use simple_useragent::UserAgentParser;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::api;
use crate::consts::{SESSION_EXPIRY_SECONDS, SESSION_TOKEN_LENGTH, UNUSABLE_PASSWORD_HASH};
use crate::context::{Context, DatabaseHelpers};
use crate::controllers::parse_body;
use crate::controllers::users::revoke_user_sessions;
use crate::models::{Session, User, UserRole};
use crate::oidc::{OidcIdentity, is_code_challenge};

// MARK: Handlers
static USER_AGENT_PARSER: LazyLock<UserAgentParser> = LazyLock::new(UserAgentParser::new);
static DUMMY_PASSWORD_HASH: LazyLock<String> =
    LazyLock::new(|| crate::utils::password_hash("invalid account password"));

#[derive(Deserialize)]
struct IpInfo {
    city: String,
    country: String,
    loc: String,
}

#[derive(Validate, FromStruct)]
#[from_struct(api::LoginBody, only_from)]
struct LoginBody {
    #[validate(email)]
    email: String,
    #[validate(ascii, length(min = 8, max = 128))]
    password: Zeroizing<String>,
}

pub(crate) fn auth_config(_req: &Request, ctx: &Context) -> Result<Response> {
    Ok(Response::with_json(api::AuthConfigResponse {
        password_enabled: ctx.auth_config.password_enabled,
        oidc_name: ctx.auth_config.oidc.as_ref().map(|oidc| oidc.name.clone()),
        oidc_roles_synced: ctx.auth_config.roles_synced(),
    }))
}

pub(crate) fn auth_login(req: &Request, ctx: &Context) -> Result<Response> {
    if !ctx.auth_config.password_enabled {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Parse and validate body
    let body = parse_body!(req, api::LoginBody, LoginBody);

    // Check login rate limit
    let ip_address = req
        .ip_from_trusted_proxies(&ctx.trusted_proxies)
        .to_string();
    if !record_login_attempt(ctx, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Find user by email
    let user = match ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE email = ? LIMIT 1",
                User::columns()
            ),
            body.email,
        )?
        .next()
        .transpose()?
    {
        Some(user) => user,
        None => {
            _ = verify_password(&body.password, &DUMMY_PASSWORD_HASH)?;
            return Ok(Response::with_status(Status::Unauthorized));
        }
    };

    // Verify password
    if let Some(err) = verify_password(&body.password, &user.password)? {
        return Ok(err);
    }

    // Create a new session for the user
    let token = create_session(req, ctx, user.id)?;

    // Clear rate limit counter on successful login
    clear_login_attempts(ctx, &ip_address);

    // Return session token
    Ok(Response::with_json(api::LoginResponse {
        user_id: user.id,
        token,
    }))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OidcAuthorizeQuery {
    app_challenge: Option<String>,
}

pub(crate) fn auth_oidc_authorize(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(oidc) = &ctx.auth_config.oidc else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let query = match req
        .url
        .query()
        .map(serde_urlencoded::from_str::<OidcAuthorizeQuery>)
    {
        None => OidcAuthorizeQuery::default(),
        Some(Ok(query)) => query,
        Some(Err(_)) => return Ok(Response::with_status(Status::BadRequest)),
    };
    if query
        .app_challenge
        .as_deref()
        .is_some_and(|challenge| !is_code_challenge(challenge))
    {
        return Ok(Response::with_status(Status::BadRequest));
    }
    match oidc.start_login(query.app_challenge) {
        Ok((url, cookie)) => Ok(Response::with_redirect(url).header("Set-Cookie", cookie)),
        Err(err) => {
            log::warn!("Can't start OIDC login: {err:#}");
            Ok(Response::with_status(Status::BadGateway))
        }
    }
}

#[derive(Validate, FromStruct)]
#[from_struct(api::OidcCallbackBody, only_from)]
struct OidcCallbackBody {
    #[validate(length(min = 1, max = 2048))]
    code: String,
    #[validate(length(min = 1, max = 128))]
    state: String,
}

pub(crate) fn auth_oidc_callback(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(oidc) = &ctx.auth_config.oidc else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let body = parse_body!(req, api::OidcCallbackBody, OidcCallbackBody);

    // A started login is used once, whatever the outcome
    let clear_cookie = oidc.clear_login_cookie();
    let respond = |res: Response| Ok(res.header("Set-Cookie", clear_cookie.clone()));

    // Check login rate limit
    let ip_address = req
        .ip_from_trusted_proxies(&ctx.trusted_proxies)
        .to_string();
    if !record_login_attempt(ctx, &ip_address) {
        return respond(Response::with_status(Status::TooManyRequests));
    }

    // Exchange code for the identity confirmed by the provider
    let Some(login) = oidc.finish_login(&body.code, &body.state, req.headers.get("Cookie")) else {
        return respond(Response::with_status(Status::Unauthorized));
    };
    let role = oidc.synced_role(&login.identity);
    let Some(mut user) = find_or_create_oidc_user(ctx, login.identity)? else {
        return respond(Response::with_status(Status::Forbidden));
    };
    if let Some(role) = role {
        sync_user_role(ctx, &mut user, role)?;
    }
    clear_login_attempts(ctx, &ip_address);

    // A login started by the Android app is handed over, the app creates its own session
    if let Some(app_challenge) = login.app_challenge {
        let app_code = ctx.oidc_app_logins.insert(app_challenge, user.id)?;
        return respond(Response::with_json(api::OidcCallbackResponse {
            user_id: None,
            token: None,
            app_code: Some(app_code),
        }));
    }

    // Create a new session for the user
    let token = create_session(req, ctx, user.id)?;
    respond(Response::with_json(api::OidcCallbackResponse {
        user_id: Some(user.id),
        token: Some(token),
        app_code: None,
    }))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::OidcAppLoginBody, only_from)]
struct OidcAppLoginBody {
    #[validate(length(min = 1, max = 128))]
    code: String,
    #[validate(length(min = 43, max = 128))]
    code_verifier: Zeroizing<String>,
}

pub(crate) fn auth_oidc_app_login(req: &Request, ctx: &Context) -> Result<Response> {
    if ctx.auth_config.oidc.is_none() {
        return Ok(Response::with_status(Status::NotFound));
    }
    let body = parse_body!(req, api::OidcAppLoginBody, OidcAppLoginBody);

    // Check login rate limit
    let ip_address = req
        .ip_from_trusted_proxies(&ctx.trusted_proxies)
        .to_string();
    if !record_login_attempt(ctx, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Collect the login that the browser finished for this app
    let Some(user_id) = ctx.oidc_app_logins.take(&body.code, &body.code_verifier) else {
        return Ok(Response::with_status(Status::Unauthorized));
    };

    // Create a new session for the app
    let token = create_session(req, ctx, user_id)?;
    clear_login_attempts(ctx, &ip_address);
    Ok(Response::with_json(api::LoginResponse { user_id, token }))
}

pub(crate) fn auth_validate(_req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx
        .auth_user
        .clone()
        .ok_or_else(|| anyhow::anyhow!("auth context missing user"))?;
    let session = ctx
        .auth_session
        .clone()
        .ok_or_else(|| anyhow::anyhow!("auth context missing session"))?;
    Ok(Response::with_json(api::AuthValidateResponse {
        user: user.into(),
        session: session.into(),
    }))
}

pub(crate) fn auth_logout(_req: &Request, ctx: &Context) -> Result<Response> {
    let token = ctx
        .auth_session
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("auth context missing session"))?
        .token
        .clone();

    // Expire the session by setting expires_at to now
    execute_args!(
        ctx.database,
        "UPDATE sessions SET expires_at = :now, updated_at = :now WHERE token = :token",
        Args {
            now: Timestamp::now(),
            token: token
        }
    )?;

    Ok(Response::with_status(Status::NoContent))
}

// MARK: Utils
/// Create a new session for the given user and return its token. The session is enriched with
/// IP geolocation and User-Agent information derived from the request.
pub(crate) fn create_session(req: &Request, ctx: &Context, user_id: Uuid) -> Result<String> {
    // Generate secure random token
    let token = {
        let mut bytes = [0u8; SESSION_TOKEN_LENGTH];
        getrandom::fill(&mut bytes)?;
        BASE64_URL_SAFE_NO_PAD.encode(bytes)
    };

    // Get IP information
    let ip_address = req
        .ip_from_trusted_proxies(&ctx.trusted_proxies)
        .to_string();
    let (ip_latitude, ip_longitude, ip_country, ip_city) = {
        if let Some(reader) = ctx.maxminddb_reader.get() {
            // Use local MaxMind DB
            match ip_address.parse::<std::net::IpAddr>() {
                Ok(ip) => match reader.lookup(ip) {
                    Ok(result) => match result.decode::<maxminddb::geoip2::City>() {
                        Ok(Some(city)) => (
                            city.location.latitude,
                            city.location.longitude,
                            city.country.iso_code,
                            city.city.names.english,
                        ),
                        _ => (None, None, None, None),
                    },
                    Err(_) => (None, None, None, None),
                },
                Err(_) => (None, None, None, None),
            }
        } else {
            // Fall back to ipinfo.io
            match Request::get(format!("https://ipinfo.io/{ip_address}/json")).fetch() {
                Ok(res) => {
                    if let Ok(ip_info) = serde_json::from_slice::<IpInfo>(&res.body) {
                        let (lat, lon) =
                            if let Some((lat_str, lon_str)) = ip_info.loc.split_once(',') {
                                (lat_str.parse::<f64>().ok(), lon_str.parse::<f64>().ok())
                            } else {
                                (None, None)
                            };
                        (lat, lon, Some(ip_info.country), Some(ip_info.city))
                    } else {
                        (None, None, None, None)
                    }
                }
                Err(_) => (None, None, None, None),
            }
        }
    };

    // Parse User-Agent header
    let (client_name, client_version, client_os) =
        if let Some(ua_str) = req.headers.get("User-Agent") {
            let ua = USER_AGENT_PARSER.parse(ua_str);
            (
                Some(ua.client.family),
                ua.client.version,
                Some(ua.os.family),
            )
        } else {
            (None, None, None)
        };

    // Create session
    let session = Session {
        user_id,
        token: token.clone(),
        ip_address,
        ip_latitude,
        ip_longitude,
        ip_country,
        ip_city,
        client_name,
        client_version,
        client_os,
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    ctx.database.insert_session(session)?;

    Ok(token)
}

/// Find the user linked to the OIDC identity, link an existing user by verified email, or
/// register a new user. Returns `None` when the identity can't log in.
fn find_or_create_oidc_user(ctx: &Context, identity: OidcIdentity) -> Result<Option<User>> {
    let find_user = |condition: &str, value: &str| -> Result<Option<User>> {
        Ok(ctx
            .database
            .query::<User>(
                format!(
                    "SELECT {} FROM users WHERE {condition} LIMIT 1",
                    User::columns()
                ),
                value.to_string(),
            )?
            .next()
            .transpose()?)
    };

    // Known identity
    if let Some(user) = find_user("oidc_subject = ?", &identity.subject)? {
        return Ok(Some(user));
    }

    // Linking and registering trust the email, so the provider must have verified it
    let Some(email) = identity.email.filter(|_| identity.email_verified) else {
        log::warn!("OIDC login rejected: provider sent no verified email");
        return Ok(None);
    };

    // Link the existing user with this email, ignoring case
    if let Some(mut user) = find_user("lower(email) = lower(?)", &email)? {
        if user.oidc_subject.is_some() {
            log::warn!("OIDC login rejected: {email} is linked to another identity");
            return Ok(None);
        }
        user.updated_at = Timestamp::now();
        execute_args!(
            ctx.database,
            "UPDATE users SET oidc_subject = :oidc_subject, updated_at = :updated_at WHERE id = :id",
            Args {
                oidc_subject: identity.subject.clone(),
                updated_at: user.updated_at,
                id: user.id
            }
        )?;
        user.oidc_subject = Some(identity.subject);
        return Ok(Some(user));
    }

    // Register a new user
    let first_name = if identity.first_name.is_empty() {
        email.split('@').next().unwrap_or_default().to_string()
    } else {
        identity.first_name
    };
    let user = User {
        first_name,
        last_name: identity.last_name,
        email,
        password: UNUSABLE_PASSWORD_HASH.to_string(),
        oidc_subject: Some(identity.subject),
        ..Default::default()
    };
    ctx.database.insert_user(user.clone())?;
    Ok(Some(user))
}

/// Apply the role from the OIDC provider groups, a demoted user loses its sessions.
fn sync_user_role(ctx: &Context, user: &mut User, role: UserRole) -> Result<()> {
    if user.role == role {
        return Ok(());
    }
    let demoted = user.role == UserRole::Admin;
    user.role = role;
    user.updated_at = Timestamp::now();
    ctx.database.transaction(|database| -> Result<()> {
        execute_args!(
            database,
            "UPDATE users SET role = :role, updated_at = :updated_at WHERE id = :id",
            Args {
                role: user.role,
                updated_at: user.updated_at,
                id: user.id
            }
        )?;
        if demoted {
            revoke_user_sessions(database, user.id)?;
        }
        Ok(())
    })?;
    log::info!(
        "OIDC groups {} {}",
        if demoted { "demoted" } else { "promoted" },
        user.email
    );
    Ok(())
}

/// Count a login attempt for the IP address, returns `false` when it made too many attempts.
fn record_login_attempt(ctx: &Context, ip_address: &str) -> bool {
    if ctx.is_e2e {
        return true;
    }
    let mut attempts = ctx.login_attempts.lock().unwrap_or_else(|p| p.into_inner());
    let now = std::time::Instant::now();
    let window = Duration::from_secs(crate::consts::LOGIN_RATE_LIMIT_WINDOW_SECONDS);
    attempts.retain(|_, (_, window_start)| now.duration_since(*window_start) < window);
    let (count, _) = attempts.entry(ip_address.to_string()).or_insert((0, now));
    *count += 1;
    *count <= crate::consts::LOGIN_RATE_LIMIT_MAX_ATTEMPTS
}

fn clear_login_attempts(ctx: &Context, ip_address: &str) {
    if !ctx.is_e2e {
        ctx.login_attempts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(ip_address);
    }
}

pub(crate) fn verify_password(plain: &str, hash: &str) -> Result<Option<Response>> {
    // Accounts without a password still take the time of a hash check
    if hash == UNUSABLE_PASSWORD_HASH {
        _ = pbkdf2::password_verify(plain, &DUMMY_PASSWORD_HASH);
        return Ok(Some(Response::with_status(Status::Unauthorized)));
    }
    match pbkdf2::password_verify(plain, hash) {
        Ok(true) => Ok(None),
        Ok(false) => Ok(Some(Response::with_status(Status::Unauthorized))),
        Err(_) => Ok(Some(Response::with_status(Status::InternalServerError))),
    }
}

// MARK: Tests
#[cfg(test)]
mod test {
    use std::sync::Arc;

    use bsql::query_args;

    use super::*;
    use crate::consts::LOGIN_RATE_LIMIT_MAX_ATTEMPTS;
    use crate::oidc::AuthConfig;
    use crate::oidc::test::test_oidc_client;
    use crate::router;
    use crate::test_utils::{insert_test_session, insert_test_user};

    fn oidc_test_context(password_enabled: bool) -> Context {
        Context {
            auth_config: Arc::new(AuthConfig {
                password_enabled,
                oidc: Some(test_oidc_client()),
            }),
            ..Context::with_test_database().expect("Can't create test database")
        }
    }

    fn identity(subject: &str, email: &str, email_verified: bool) -> OidcIdentity {
        OidcIdentity {
            subject: subject.to_string(),
            email: Some(email.to_string()),
            email_verified,
            first_name: "Jane".to_string(),
            last_name: "Doe".to_string(),
            groups: None,
        }
    }

    #[test]
    fn test_auth_config_password_only() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx);

        let res = router.handle(&Request::get("http://localhost/api/auth/config"));
        assert_eq!(res.status, Status::Ok);
        let config = serde_json::from_slice::<api::AuthConfigResponse>(&res.body).unwrap();
        assert!(config.password_enabled);
        assert_eq!(config.oidc_name, None);
    }

    #[test]
    fn test_auth_config_oidc_only() {
        let router = router(oidc_test_context(false));

        let res = router.handle(&Request::get("http://localhost/api/auth/config"));
        assert_eq!(res.status, Status::Ok);
        let config = serde_json::from_slice::<api::AuthConfigResponse>(&res.body).unwrap();
        assert!(!config.password_enabled);
        assert_eq!(config.oidc_name.as_deref(), Some("Authentik"));
    }

    #[test]
    fn test_auth_login_password_disabled() {
        let ctx = oidc_test_context(false);
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"john@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_auth_login_user_without_password() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        ctx.database
            .insert_user(User {
                email: "jane@example.com".to_string(),
                password: UNUSABLE_PASSWORD_HASH.to_string(),
                ..Default::default()
            })
            .unwrap();

        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"jane@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_oidc_disabled() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx);

        let res = router.handle(&Request::get("http://localhost/api/auth/oidc/authorize"));
        assert_eq!(res.status, Status::NotFound);
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/callback")
                .header("Content-Type", "application/json")
                .body(r#"{"code":"code","state":"state"}"#),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_auth_oidc_authorize() {
        let router = router(oidc_test_context(true));

        let res = router.handle(&Request::get("http://localhost/api/auth/oidc/authorize"));
        assert_eq!(res.status, Status::TemporaryRedirect);
        let location = res.headers.get("Location").unwrap();
        assert!(location.starts_with("https://auth.example.com/application/o/authorize/?"));
        let cookie = res.headers.get("Set-Cookie").unwrap();
        assert!(cookie.starts_with("plaat2fa_oidc_login="));
        assert!(cookie.contains("; HttpOnly; SameSite=Lax; Secure"));
    }

    #[test]
    fn test_auth_oidc_authorize_app_challenge() {
        let router = router(oidc_test_context(true));

        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        let res = router.handle(&Request::get(format!(
            "http://localhost/api/auth/oidc/authorize?appChallenge={challenge}"
        )));
        assert_eq!(res.status, Status::TemporaryRedirect);
        let cookie = res.headers.get("Set-Cookie").unwrap();
        assert!(cookie.contains(&format!(".{challenge};")));

        let res = router.handle(&Request::get(
            "http://localhost/api/auth/oidc/authorize?appChallenge=short",
        ));
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_auth_oidc_app_login() {
        let ctx = oidc_test_context(true);
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let app_login = |code: &str, verifier: &str| {
            router.handle(
                &Request::post("http://localhost/api/auth/oidc/app-login")
                    .header("Content-Type", "application/json")
                    .body(format!(
                        r#"{{"code":"{code}","codeVerifier":"{verifier}"}}"#
                    )),
            )
        };

        // The app collects the login once with the verifier of its challenge
        let code = ctx
            .oidc_app_logins
            .insert(
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
                user.id,
            )
            .unwrap();
        assert_eq!(
            app_login(&code, &"x".repeat(43)).status,
            Status::Unauthorized
        );
        let code = ctx
            .oidc_app_logins
            .insert(
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
                user.id,
            )
            .unwrap();
        let res = app_login(&code, verifier);
        assert_eq!(res.status, Status::Ok);
        let login = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
        assert_eq!(login.user_id, user.id);
        assert_eq!(app_login(&code, verifier).status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_oidc_app_login_disabled() {
        let router = router(Context::with_test_database().expect("Can't create test database"));
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/app-login")
                .header("Content-Type", "application/json")
                .body(r#"{"code":"code","codeVerifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"}"#),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_auth_oidc_callback_not_started_in_browser() {
        let router = router(oidc_test_context(true));

        // A callback link without the login cookie of this browser is rejected (login CSRF)
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/callback")
                .header("Content-Type", "application/json")
                .body(r#"{"code":"code","state":"state"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
        assert!(
            res.headers
                .get("Set-Cookie")
                .unwrap()
                .starts_with("plaat2fa_oidc_login=; ")
        );

        // A login cookie for another state is rejected too
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/callback")
                .header("Content-Type", "application/json")
                .header(
                    "Cookie",
                    format!(
                        "plaat2fa_oidc_login=other.nonce.verifier.{}.",
                        Timestamp::now().as_second()
                    ),
                )
                .body(r#"{"code":"code","state":"state"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_oidc_callback_rate_limiting() {
        let router = router(oidc_test_context(true));
        let callback = || {
            router.handle(
                &Request::post("http://localhost/api/auth/oidc/callback")
                    .header("Content-Type", "application/json")
                    .body(r#"{"code":"code","state":"state"}"#),
            )
        };
        for _ in 0..LOGIN_RATE_LIMIT_MAX_ATTEMPTS {
            assert_eq!(callback().status, Status::Unauthorized);
        }
        assert_eq!(callback().status, Status::TooManyRequests);
    }

    #[test]
    fn test_oidc_user_known_subject() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let user = User {
            email: "jane@example.com".to_string(),
            oidc_subject: Some("subject".to_string()),
            ..Default::default()
        };
        ctx.database.insert_user(user.clone()).unwrap();

        // Known identities log in without email checks
        let found = find_or_create_oidc_user(&ctx, identity("subject", "other@example.com", false))
            .unwrap()
            .unwrap();
        assert_eq!(found.id, user.id);
    }

    #[test]
    fn test_oidc_user_link_by_verified_email() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        assert!(
            find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", false))
                .unwrap()
                .is_none()
        );
        let linked = find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", true))
            .unwrap()
            .unwrap();
        assert_eq!(linked.id, user.id);
        assert_eq!(
            ctx.database
                .query_some::<Option<String>>(
                    "SELECT oidc_subject FROM users WHERE id = ?",
                    user.id
                )
                .unwrap()
                .as_deref(),
            Some("subject")
        );

        // A linked user can't be taken over by another identity with the same email
        assert!(
            find_or_create_oidc_user(&ctx, identity("other", "jane@example.com", true))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_oidc_user_link_email_ignores_case() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        let linked = find_or_create_oidc_user(&ctx, identity("subject", "Jane@Example.com", true))
            .unwrap()
            .unwrap();
        assert_eq!(linked.id, user.id);
    }

    #[test]
    fn test_sync_user_role() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let mut user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        insert_test_session(&ctx, user.id, "jane-session");
        let user_id = user.id;
        let stored_role = || {
            ctx.database
                .query_some::<UserRole>("SELECT role FROM users WHERE id = ?", user_id)
                .unwrap()
        };
        let active_sessions = || {
            ctx.database
                .query_some::<i64>(
                    "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ?",
                    (user_id, Timestamp::now()),
                )
                .unwrap()
        };

        // Promotion keeps the sessions
        sync_user_role(&ctx, &mut user, UserRole::Admin).unwrap();
        assert_eq!(user.role, UserRole::Admin);
        assert_eq!(stored_role(), UserRole::Admin);
        assert_eq!(active_sessions(), 1);

        // Demotion ends the sessions that still have admin rights
        sync_user_role(&ctx, &mut user, UserRole::Normal).unwrap();
        assert_eq!(stored_role(), UserRole::Normal);
        assert_eq!(active_sessions(), 0);
    }

    #[test]
    fn test_oidc_user_register() {
        let ctx = Context::with_test_database().expect("Can't create test database");

        let user = find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", true))
            .unwrap()
            .unwrap();
        assert_eq!(user.first_name, "Jane");
        assert_eq!(user.email, "jane@example.com");
        assert_eq!(user.password, UNUSABLE_PASSWORD_HASH);
        assert_eq!(user.oidc_subject.as_deref(), Some("subject"));
        assert_eq!(
            ctx.database
                .query_some::<i64>(
                    "SELECT COUNT(id) FROM users WHERE oidc_subject = 'subject'",
                    ()
                )
                .unwrap(),
            1
        );
    }

    #[test]
    fn test_auth_login() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"john@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
        assert!(!response.token.is_empty());
    }

    #[test]
    fn test_auth_login_incorrect_password() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"john@example.com","password":"wrongpassword"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_login_non_existent_email() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"notfound@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_logout() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "test-token-123");

        let res = router.handle(
            &Request::post("http://localhost/api/auth/logout")
                .header("Authorization", "Bearer test-token-123"),
        );
        assert_eq!(res.status, Status::NoContent);
        let expired_session = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions WHERE token = :token LIMIT 1",
                Session::columns()
            ),
            Args {
                token: "test-token-123".to_string()
            }
        )
        .unwrap()
        .next()
        .map(|r| r.unwrap())
        .unwrap();
        assert!(expired_session.expires_at <= Timestamp::now());
    }

    #[test]
    fn test_get_authenticated_user_valid_token() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "valid-token-456");

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate")
                .header("Authorization", "Bearer valid-token-456"),
        );
        assert_eq!(res.status, Status::Ok);
    }

    #[test]
    fn test_get_authenticated_user_invalid_token() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate")
                .header("Authorization", "Bearer invalid-token"),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_get_authenticated_user_expired_session() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        // Expired session - can't use insert_test_session since it sets a future expiry
        ctx.database
            .insert_session(Session {
                user_id: user.id,
                token: "expired-token-789".to_string(),
                expires_at: Timestamp::now() - Duration::from_secs(3600),
                ..Default::default()
            })
            .unwrap();

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate")
                .header("Authorization", "Bearer expired-token-789"),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_login_rate_limiting() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        // The first LOGIN_RATE_LIMIT_MAX_ATTEMPTS attempts should proceed (wrong password returns 401)
        for _ in 0..LOGIN_RATE_LIMIT_MAX_ATTEMPTS {
            let res = router.handle(
                &Request::post("http://localhost/api/auth/login")
                    .header("Content-Type", "application/json")
                    .body(r#"{"email":"jane@example.com","password":"wrongpassword"}"#),
            );
            assert_eq!(res.status, Status::Unauthorized);
        }

        // The next attempt must be rejected with 429 before even checking credentials
        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"jane@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::TooManyRequests);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use bsql::execute_args;
use from_derive::FromStruct;
use jiff::Timestamp;
use serde::Deserialize;
use simple_useragent::UserAgentParser;
use small_http::{Request, Response, Status};
use validate::Validate;
use zeroize::Zeroizing;

use crate::RequestExt;
use crate::auth::consts::{OIDC_UNCHECKED_SESSION_EXPIRY_SECONDS, SESSION_EXPIRY_SECONDS};
use crate::auth::controllers::users::{get_user, revoke_user_sessions};
use crate::auth::layers::CSRF_HEADER;
use crate::auth::models::session::Session;
use crate::auth::models::user::{User, UserRole};
use crate::auth::oidc::OidcIdentity;
use crate::auth::password::{UNUSABLE_PASSWORD_HASH, password_verify};
use crate::auth::{Auth, api, hash_token, is_code_challenge, mails, random_token};

static USER_AGENT_PARSER: LazyLock<UserAgentParser> = LazyLock::new(UserAgentParser::new);

// MARK: Handlers
#[derive(Validate, FromStruct)]
#[from_struct(api::LoginBody, only_from)]
struct LoginBody {
    #[validate(email)]
    email: String,
    #[validate(ascii, length(min = 8, max = 128))]
    password: Zeroizing<String>,
}

pub(crate) fn auth_config(_req: &Request, ctx: &Auth) -> Result<Response> {
    Ok(Response::with_json(api::AuthConfigResponse {
        password_enabled: ctx.auth_config.password_enabled,
        oidc_name: ctx.auth_config.oidc.as_ref().map(|oidc| oidc.name.clone()),
        oidc_roles_synced: ctx.auth_config.roles_synced(),
        password_reset_enabled: ctx.password_reset_enabled(),
    }))
}

pub(crate) fn auth_login(req: &Request, ctx: &Auth) -> Result<Response> {
    if !ctx.auth_config.password_enabled {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Parse and validate body
    let body: LoginBody = req.validated_body::<api::LoginBody, _>()?;

    // Check login rate limit
    let ip_address = ctx.client_ip(req);
    if !ctx.record_ip_attempt(LOGIN_ATTEMPTS, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Find user by email
    let user = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE lower(email) = lower(?1) ORDER BY email = ?1 DESC LIMIT 1",
            User::columns()
        ),
        body.email,
    )?;

    // Verify password, unknown users take as long as wrong passwords
    let hash = user.as_ref().map(|user| user.password.as_str());
    let Some(user) = user
        .as_ref()
        .filter(|_| password_verify(&body.password, hash))
    else {
        // An unknown email is not logged, it can be a password typed in the wrong field
        match &user {
            Some(user) => log::warn!("Failed login of {} from {ip_address}", user.email),
            None => log::warn!("Failed login of an unknown user from {ip_address}"),
        }
        return Ok(Response::with_status(Status::Unauthorized));
    };

    // Create a new session for the user
    let token = create_session(req, ctx, user, None)?;

    // Only failed logins count. Clearing the counter would let any user guess on forever by
    // logging in to their own account in between
    ctx.forgive_ip_attempt(LOGIN_ATTEMPTS, &ip_address);

    // Return session token
    Ok(with_session_cookie(
        req,
        ctx,
        Response::with_json(api::LoginResponse {
            user_id: user.id,
            token: token.clone(),
        }),
        &token,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OidcAuthorizeQuery {
    app_challenge: Option<String>,
    app_port: Option<u16>,
}

pub(crate) fn auth_oidc_authorize(req: &Request, ctx: &Auth) -> Result<Response> {
    let Some(oidc) = &ctx.auth_config.oidc else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let query = req.parse_query::<OidcAuthorizeQuery>()?;
    let invalid_challenge = query
        .app_challenge
        .as_deref()
        .is_some_and(|challenge| !ctx.options.app_logins || !is_code_challenge(challenge));
    // A desktop app waits on a port of this computer, only for a login that it started
    let invalid_port = query
        .app_port
        .is_some_and(|port| port == 0 || query.app_challenge.is_none());
    if invalid_challenge || invalid_port {
        return Ok(Response::with_status(Status::BadRequest));
    }
    match oidc.start_login(query.app_challenge, query.app_port) {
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

pub(crate) fn auth_oidc_callback(req: &Request, ctx: &Auth) -> Result<Response> {
    let Some(oidc) = &ctx.auth_config.oidc else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let body: OidcCallbackBody = req.validated_body::<api::OidcCallbackBody, _>()?;

    // A started login is used once, whatever the outcome
    let clear_cookie = oidc.clear_login_cookie();
    let respond = |mut res: Response| {
        res.headers
            .append("Set-Cookie".to_string(), clear_cookie.clone());
        Ok(res)
    };

    // Check login rate limit
    let ip_address = ctx.client_ip(req);
    if !ctx.record_ip_attempt(LOGIN_ATTEMPTS, &ip_address) {
        return respond(Response::with_status(Status::TooManyRequests));
    }

    // Exchange code for the identity confirmed by the provider
    let Some(login) = oidc.finish_login(&body.code, &body.state, req) else {
        return respond(Response::with_status(Status::Unauthorized));
    };
    let role = oidc.synced_role(&login.identity);
    let Some(mut user) = find_or_create_oidc_user(ctx, login.identity)? else {
        return respond(Response::with_status(Status::Forbidden));
    };
    if let Some(role) = role {
        sync_user_role(ctx, &mut user, role)?;
    }
    ctx.forgive_ip_attempt(LOGIN_ATTEMPTS, &ip_address);

    // A login started by a native app is handed over, the app creates its own session
    if let Some(app_challenge) = login.app_challenge {
        let app_code = ctx
            .oidc_app_logins
            .insert(app_challenge, user.id, login.refresh_token)?;
        return respond(Response::with_json(api::OidcCallbackResponse {
            user_id: None,
            token: None,
            app_code: Some(app_code),
            app_port: login.app_port,
        }));
    }

    // Create a new session for the user
    let token = create_session(req, ctx, &user, login.refresh_token)?;
    respond(with_session_cookie(
        req,
        ctx,
        Response::with_json(api::OidcCallbackResponse {
            user_id: Some(user.id),
            token: Some(token.clone()),
            app_code: None,
            app_port: None,
        }),
        &token,
    ))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::OidcAppLoginBody, only_from)]
struct OidcAppLoginBody {
    #[validate(length(min = 1, max = 128))]
    code: String,
    #[validate(length(min = 43, max = 128))]
    code_verifier: Zeroizing<String>,
}

pub(crate) fn auth_oidc_app_login(req: &Request, ctx: &Auth) -> Result<Response> {
    if ctx.auth_config.oidc.is_none() || !ctx.options.app_logins {
        return Ok(Response::with_status(Status::NotFound));
    }
    let body: OidcAppLoginBody = req.validated_body::<api::OidcAppLoginBody, _>()?;

    // Check login rate limit
    let ip_address = ctx.client_ip(req);
    if !ctx.record_ip_attempt(LOGIN_ATTEMPTS, &ip_address) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Collect the login that the browser finished for this app
    let Some((user_id, refresh_token)) = ctx.oidc_app_logins.take(&body.code, &body.code_verifier)
    else {
        return Ok(Response::with_status(Status::Unauthorized));
    };
    let Some(user) = get_user(user_id, ctx)? else {
        return Ok(Response::with_status(Status::Unauthorized));
    };

    // Create a new session for the app
    let token = create_session(req, ctx, &user, refresh_token)?;
    ctx.forgive_ip_attempt(LOGIN_ATTEMPTS, &ip_address);
    Ok(Response::with_json(api::LoginResponse {
        user_id: user.id,
        token,
    }))
}

pub(crate) fn auth_validate(_req: &Request, ctx: &Auth) -> Result<Response> {
    let user = ctx
        .user
        .clone()
        .ok_or_else(|| anyhow::anyhow!("auth context missing user"))?;
    let session = ctx
        .session
        .clone()
        .ok_or_else(|| anyhow::anyhow!("auth context missing session"))?;
    Ok(Response::with_json(api::AuthValidateResponse {
        user: user.into(),
        session: session.into(),
    }))
}

pub(crate) fn auth_logout(req: &Request, ctx: &Auth) -> Result<Response> {
    let session = ctx
        .session
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("auth context missing session"))?;

    // Expire the session by setting expires_at to now
    execute_args!(
        ctx.database,
        "UPDATE sessions SET expires_at = :now, updated_at = :now WHERE id = :id",
        Args {
            now: Timestamp::now(),
            id: session.id
        }
    )?;

    Ok(with_session_cookie(
        req,
        ctx,
        Response::with_status(Status::NoContent),
        "",
    ))
}

// MARK: Utils
/// Give the web app, which sends the CSRF header, the session token as HttpOnly cookie too, so its
/// scripts never hold it. An empty token removes the cookie.
pub(crate) fn with_session_cookie(
    req: &Request,
    ctx: &Auth,
    mut res: Response,
    token: &str,
) -> Response {
    if req.headers.get(CSRF_HEADER).is_some()
        && let Some(cookie) = ctx.session_cookie(token)
    {
        res.headers.append("Set-Cookie".to_string(), cookie);
    }
    res
}

/// The rate limit key prefix of logins per client IP address
const LOGIN_ATTEMPTS: &str = "login";

/// Create a new session for the given user and return its token. The session is enriched with
/// IP geolocation and User-Agent information derived from the request. An OIDC login gives a
/// refresh token to check the session with the provider.
pub(crate) fn create_session(
    req: &Request,
    ctx: &Auth,
    user: &User,
    oidc_refresh_token: Option<String>,
) -> Result<String> {
    let token = random_token();

    // Get IP information
    let ip_address = ctx.client_ip(req);
    // Look up the location of the IP address in the local DB-IP database, when it is loaded
    let city = ctx
        .maxminddb_reader
        .get()
        .zip(ip_address.parse::<std::net::IpAddr>().ok())
        .and_then(|(reader, ip)| {
            reader
                .lookup(ip)
                .ok()?
                .decode::<maxminddb::geoip2::City>()
                .ok()?
        });
    let (ip_latitude, ip_longitude, ip_country, ip_city) = match city {
        Some(city) => (
            city.location.latitude,
            city.location.longitude,
            city.country.iso_code,
            city.city.names.english,
        ),
        None => (None, None, None, None),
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
        user_id: user.id,
        token_hash: hash_token(&token),
        ip_address,
        ip_latitude,
        ip_longitude,
        ip_country,
        ip_city,
        client_name,
        client_version,
        client_os,
        expires_at: Timestamp::now()
            + Duration::from_secs(session_expiry(ctx, user, &oidc_refresh_token)),
        oidc_checked_at: oidc_refresh_token.as_ref().map(|_| Timestamp::now()),
        oidc_refresh_token,
        ..Default::default()
    };
    let alert = ctx.options.login_alerts && is_new_device(ctx, &session)?;
    ctx.insert_session(session.clone())?;
    if alert && ctx.record_attempt(&format!("login-alert:{}", user.id)) {
        mails::send_login_alert(req, ctx, user, &session)?;
    }

    Ok(token)
}

/// Seconds a new session lasts, sessions of OIDC users that can't be checked with the provider end
/// sooner
fn session_expiry(ctx: &Auth, user: &User, oidc_refresh_token: &Option<String>) -> u64 {
    if ctx.auth_config.oidc.is_some() && user.oidc_subject.is_some() && oidc_refresh_token.is_none()
    {
        OIDC_UNCHECKED_SESSION_EXPIRY_SECONDS
    } else {
        SESSION_EXPIRY_SECONDS
    }
}

/// Whether the user logged in before, but never with this browser or app from this country
fn is_new_device(ctx: &Auth, session: &Session) -> Result<bool> {
    Ok(ctx.database.query_some::<bool>(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE user_id = ?1) AND NOT EXISTS (
            SELECT 1 FROM sessions WHERE user_id = ?1 AND client_name IS ?2 AND client_os IS ?3 AND ip_country IS ?4
        )",
        (
            session.user_id,
            session.client_name.clone(),
            session.client_os.clone(),
            session.ip_country.clone(),
        ),
    )?)
}

/// Find the user linked to the OIDC identity, link an existing user by verified email, or
/// register a new user. Returns `None` when the identity can't log in.
fn find_or_create_oidc_user(ctx: &Auth, identity: OidcIdentity) -> Result<Option<User>> {
    let find_user = |condition: &str, value: &str| -> Result<Option<User>> {
        Ok(ctx.database.query_first::<User>(
            format!(
                "SELECT {} FROM users WHERE {condition} LIMIT 1",
                User::columns()
            ),
            value.to_string(),
        )?)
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
    ctx.insert_user(user.clone())?;
    Ok(Some(user))
}

/// Apply the role from the OIDC provider groups, a demoted user loses its sessions. Returns
/// whether the user is demoted.
pub(crate) fn sync_user_role(ctx: &Auth, user: &mut User, role: UserRole) -> Result<bool> {
    if user.role == role {
        return Ok(false);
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
            revoke_user_sessions(database, user.id, None)?;
        }
        Ok(())
    })?;
    log::info!(
        "OIDC groups {} {}",
        if demoted { "demoted" } else { "promoted" },
        user.email
    );
    Ok(demoted)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bsql::query_args;

    use super::*;
    use crate::auth::RateLimiter;
    use crate::auth::oidc::AuthConfig;
    use crate::auth::oidc::tests::test_oidc_client;
    use crate::auth::test_utils::{insert_test_session, insert_test_user, router};

    fn rate_limited_test_context() -> Auth {
        Auth {
            rate_limiter: Some(Arc::default()),
            ..Auth::with_test_database()
        }
    }

    fn oidc_test_context(password_enabled: bool) -> Auth {
        Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled,
                oidc: Some(test_oidc_client()),
            }),
            ..rate_limited_test_context()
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
        let ctx = Auth::with_test_database();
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
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        ctx.insert_user(User {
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
        let ctx = Auth::with_test_database();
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
        assert!(cookie.starts_with("small_web_framework_oidc_login="));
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

        // A desktop app also gives the port where it waits for the login
        let res = router.handle(&Request::get(format!(
            "http://localhost/api/auth/oidc/authorize?appChallenge={challenge}&appPort=49152"
        )));
        assert_eq!(res.status, Status::TemporaryRedirect);
        let cookie = res.headers.get("Set-Cookie").unwrap();
        assert!(cookie.contains(&format!(".{challenge}.49152;")));
        for query in [
            "appPort=49152".to_string(),
            format!("appChallenge={challenge}&appPort=0"),
            format!("appChallenge={challenge}&appPort=70000"),
        ] {
            let res = router.handle(&Request::get(format!(
                "http://localhost/api/auth/oidc/authorize?{query}"
            )));
            assert_eq!(res.status, Status::BadRequest, "{query}");
        }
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
                None,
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
                Some("refresh".to_string()),
            )
            .unwrap();
        let res = app_login(&code, verifier);
        assert_eq!(res.status, Status::Ok);
        let login = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
        assert_eq!(login.user_id, user.id);

        // The session of the app is checked with the provider with the refresh token of the login
        let session = ctx
            .database
            .query_first::<Session>(
                format!(
                    "SELECT {} FROM sessions WHERE token_hash = ?",
                    Session::columns()
                ),
                hash_token(&login.token),
            )
            .unwrap()
            .unwrap();
        assert_eq!(session.oidc_refresh_token.as_deref(), Some("refresh"));
        assert!(session.oidc_checked_at.is_some());
        assert_eq!(app_login(&code, verifier).status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_oidc_app_login_disabled() {
        let router = router(Auth::with_test_database());
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/app-login")
                .header("Content-Type", "application/json")
                .body(
                    r#"{"code":"code","codeVerifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"}"#,
                ),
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
                .starts_with("small_web_framework_oidc_login=; ")
        );

        // A login cookie for another state is rejected too
        let res = router.handle(
            &Request::post("http://localhost/api/auth/oidc/callback")
                .header("Content-Type", "application/json")
                .header(
                    "Cookie",
                    format!(
                        "small_web_framework_oidc_login=other.nonce.verifier.{}.",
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
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            assert_eq!(callback().status, Status::Unauthorized);
        }
        assert_eq!(callback().status, Status::TooManyRequests);
    }

    #[test]
    fn test_oidc_user_known_subject() {
        let ctx = Auth::with_test_database();
        let user = User {
            email: "jane@example.com".to_string(),
            oidc_subject: Some("subject".to_string()),
            ..Default::default()
        };
        ctx.insert_user(user.clone()).unwrap();

        // Known identities log in without email checks
        let found = find_or_create_oidc_user(&ctx, identity("subject", "other@example.com", false))
            .unwrap()
            .unwrap();
        assert_eq!(found.id, user.id);
    }

    #[test]
    fn test_oidc_user_link_by_verified_email() {
        let ctx = Auth::with_test_database();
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
        let ctx = Auth::with_test_database();
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        let linked = find_or_create_oidc_user(&ctx, identity("subject", "Jane@Example.com", true))
            .unwrap()
            .unwrap();
        assert_eq!(linked.id, user.id);
    }

    #[test]
    fn test_sync_user_role() {
        let ctx = Auth::with_test_database();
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
        let ctx = Auth::with_test_database();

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
        let ctx = Auth::with_test_database();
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
    fn test_auth_login_web_session_cookie() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");
        let login = |csrf: bool| {
            let req = Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"john@example.com","password":"password123"}"#);
            router.handle(&if csrf {
                req.header(CSRF_HEADER, "Test")
            } else {
                req
            })
        };

        // Only the web app, which sends the CSRF header, gets the cookie
        assert_eq!(login(false).headers.get("Set-Cookie"), None);
        let res = login(true);
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .token;
        assert_eq!(
            res.headers.get("Set-Cookie"),
            Some(
                format!(
                    "small_web_framework_session={token}; Path=/; Max-Age={SESSION_EXPIRY_SECONDS}; HttpOnly; SameSite=Lax"
                )
                .as_str()
            )
        );
    }

    #[test]
    fn test_session_cookie_auth() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "cookie-token");
        let cookie = "small_web_framework_session=cookie-token";

        let res = router
            .handle(&Request::get("http://localhost/api/auth/validate").header("Cookie", cookie));
        assert_eq!(res.status, Status::Ok);

        // Other sites can send the cookie but not the CSRF header
        let res = router
            .handle(&Request::post("http://localhost/api/auth/logout").header("Cookie", cookie));
        assert_eq!(res.status, Status::Unauthorized);
        let res = router.handle(
            &Request::post("http://localhost/api/auth/logout")
                .header("Cookie", cookie)
                .header(CSRF_HEADER, "Test"),
        );
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(
            res.headers.get("Set-Cookie"),
            Some("small_web_framework_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax")
        );
    }

    #[test]
    fn test_auth_login_incorrect_password() {
        let ctx = Auth::with_test_database();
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
        let ctx = Auth::with_test_database();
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
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "test-token-123");

        let res = router.handle(
            &Request::post("http://localhost/api/auth/logout").bearer_auth("test-token-123"),
        );
        assert_eq!(res.status, Status::NoContent);
        let expired_session = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions WHERE token_hash = :token_hash LIMIT 1",
                Session::columns()
            ),
            Args {
                token_hash: hash_token("test-token-123")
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
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "valid-token-456");

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate").bearer_auth("valid-token-456"),
        );
        assert_eq!(res.status, Status::Ok);
    }

    #[test]
    fn test_get_authenticated_user_invalid_token() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate").bearer_auth("invalid-token"),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_get_authenticated_user_expired_session() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        // Expired session - can't use insert_test_session since it sets a future expiry
        ctx.insert_session(Session {
            user_id: user.id,
            token_hash: hash_token("expired-token-789"),
            expires_at: Timestamp::now() - Duration::from_secs(3600),
            ..Default::default()
        })
        .unwrap();

        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate").bearer_auth("expired-token-789"),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_auth_login_rate_limiting() {
        let ctx = rate_limited_test_context();
        let router = router(ctx.clone());
        insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        // The first RateLimiter::MAX_ATTEMPTS attempts should proceed (wrong password returns 401)
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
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

    #[test]
    fn test_login_alert_for_new_devices() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");
        let login = |user_agent: &str| {
            let res = router.handle(
                &Request::post("http://localhost/api/auth/login")
                    .header("Content-Type", "application/json")
                    .header("User-Agent", user_agent)
                    .body(r#"{"email":"john@example.com","password":"password123"}"#),
            );
            assert_eq!(res.status, Status::Ok);
            ctx.mailer.sent().len()
        };
        let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

        // No mails for the first login and known devices
        assert_eq!(login(firefox), 0);
        assert_eq!(login(firefox), 0);
        assert_eq!(login("curl/8.0"), 1);
        assert_eq!(login("curl/8.0"), 1);
        let mail = ctx.mailer.sent().remove(0);
        assert_eq!(mail.to, "john@example.com");
        assert!(mail.body.contains("Device: curl"));
    }

    #[test]
    fn test_app_logins_disabled() {
        let mut ctx = oidc_test_context(true);
        ctx.options.app_logins = false;
        let res = router(ctx).handle(&Request::get(
            "http://localhost/api/auth/oidc/authorize?appChallenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        ));
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_own_login_gives_no_extra_attempts() {
        let ctx = rate_limited_test_context();
        let router = router(ctx.clone());
        insert_test_user(&ctx, "John", "Doe", "john@example.com");
        let login = |email: &str, password: &str| {
            router
                .handle(
                    &Request::post("http://localhost/api/auth/login")
                        .header("Content-Type", "application/json")
                        .body(format!(r#"{{"email":"{email}","password":"{password}"}}"#)),
                )
                .status
        };
        for _ in 0..RateLimiter::MAX_ATTEMPTS - 1 {
            assert_eq!(login("jane@example.com", "guess123"), Status::Unauthorized);
        }
        // The case of the email doesn't matter
        assert_eq!(login("John@Example.com", "password123"), Status::Ok);
        assert_eq!(login("jane@example.com", "guess123"), Status::Unauthorized);
        assert_eq!(
            login("jane@example.com", "guess123"),
            Status::TooManyRequests
        );
    }
}

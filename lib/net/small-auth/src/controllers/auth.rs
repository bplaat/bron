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

use crate::consts::SESSION_EXPIRY_SECONDS;
use crate::controllers::parse_body;
use crate::controllers::users::{get_user, revoke_user_sessions};
use crate::models::session::Session;
use crate::models::user::{User, UserRole};
use crate::oidc::OidcIdentity;
use crate::password::{UNUSABLE_PASSWORD_HASH, password_verify};
use crate::{Auth, api, hash_token, ip_network, is_code_challenge, mails, random_token};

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
    let body = parse_body!(req, api::LoginBody, LoginBody);

    // Check login rate limit
    let attempts_key = login_attempts_key(req, ctx);
    if !ctx.record_attempt(&attempts_key) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Find user by email
    let user = ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE lower(email) = lower(?1) ORDER BY email = ?1 DESC LIMIT 1",
                User::columns()
            ),
            body.email,
        )?
        .next()
        .transpose()?;

    // Verify password, unknown users take as long as wrong passwords
    let hash = user.as_ref().map(|user| user.password.as_str());
    let Some(user) = user
        .as_ref()
        .filter(|_| password_verify(&body.password, hash))
    else {
        return Ok(Response::with_status(Status::Unauthorized));
    };

    // Create a new session for the user
    let token = create_session(req, ctx, user)?;

    // Only failed logins count. Clearing the counter would let any user guess on forever by
    // logging in to their own account in between
    ctx.forgive_attempt(&attempts_key);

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

pub(crate) fn auth_oidc_authorize(req: &Request, ctx: &Auth) -> Result<Response> {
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
        .is_some_and(|challenge| !ctx.options.app_logins || !is_code_challenge(challenge))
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

pub(crate) fn auth_oidc_callback(req: &Request, ctx: &Auth) -> Result<Response> {
    let Some(oidc) = &ctx.auth_config.oidc else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let body = parse_body!(req, api::OidcCallbackBody, OidcCallbackBody);

    // A started login is used once, whatever the outcome
    let clear_cookie = oidc.clear_login_cookie();
    let respond = |res: Response| Ok(res.header("Set-Cookie", clear_cookie.clone()));

    // Check login rate limit
    let attempts_key = login_attempts_key(req, ctx);
    if !ctx.record_attempt(&attempts_key) {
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
    ctx.forgive_attempt(&attempts_key);

    // A login started by a native app is handed over, the app creates its own session
    if let Some(app_challenge) = login.app_challenge {
        let app_code = ctx.oidc_app_logins.insert(app_challenge, user.id)?;
        return respond(Response::with_json(api::OidcCallbackResponse {
            user_id: None,
            token: None,
            app_code: Some(app_code),
        }));
    }

    // Create a new session for the user
    let token = create_session(req, ctx, &user)?;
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

pub(crate) fn auth_oidc_app_login(req: &Request, ctx: &Auth) -> Result<Response> {
    if ctx.auth_config.oidc.is_none() || !ctx.options.app_logins {
        return Ok(Response::with_status(Status::NotFound));
    }
    let body = parse_body!(req, api::OidcAppLoginBody, OidcAppLoginBody);

    // Check login rate limit
    let attempts_key = login_attempts_key(req, ctx);
    if !ctx.record_attempt(&attempts_key) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Collect the login that the browser finished for this app
    let user = match ctx.oidc_app_logins.take(&body.code, &body.code_verifier) {
        Some(user_id) => get_user(user_id, ctx)?,
        None => None,
    };
    let Some(user) = user else {
        return Ok(Response::with_status(Status::Unauthorized));
    };

    // Create a new session for the app
    let token = create_session(req, ctx, &user)?;
    ctx.forgive_attempt(&attempts_key);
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

pub(crate) fn auth_logout(_req: &Request, ctx: &Auth) -> Result<Response> {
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

    Ok(Response::with_status(Status::NoContent))
}

// MARK: Utils
fn login_attempts_key(req: &Request, ctx: &Auth) -> String {
    format!("login:{}", ip_network(&ctx.client_ip(req)))
}

/// Create a new session for the given user and return its token. The session is enriched with
/// IP geolocation and User-Agent information derived from the request.
pub(crate) fn create_session(req: &Request, ctx: &Auth, user: &User) -> Result<String> {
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
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    let alert = ctx.options.login_alerts && is_new_device(ctx, &session)?;
    ctx.insert_session(session.clone())?;
    if alert && ctx.record_attempt(&format!("login-alert:{}", user.id)) {
        mails::send_login_alert(req, ctx, user, &session)?;
    }

    Ok(token)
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
    ctx.insert_user(user.clone())?;
    Ok(Some(user))
}

/// Apply the role from the OIDC provider groups, a demoted user loses its sessions.
fn sync_user_role(ctx: &Auth, user: &mut User, role: UserRole) -> Result<()> {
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
            revoke_user_sessions(database, user.id, None)?;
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

// MARK: Tests
#[cfg(test)]
mod test;

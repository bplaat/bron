/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! OpenID Connect provider with the Authorization Code flow. The server origin is the one issuer
//! of all apps. Codes and tokens are random, single purpose and stored as hashes.

use std::time::Duration;

use base64::prelude::*;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::consts::{
    ACCESS_TOKEN_EXPIRY_SECONDS, AUTH_CODE_EXPIRY_SECONDS, REFRESH_TOKEN_EXPIRY_SECONDS,
};
use crate::context::Context;
use crate::controllers::{client_ip, redirect};
use crate::crypto::{
    code_challenge, ct_eq, hash_token, is_code_challenge, is_code_verifier, random_token,
};
use crate::layers::lookup_session;
use crate::models::app::{can_access, find_app, url_origin};
use crate::models::event::log_event;
use crate::models::{App, AppKind, AuthCode, EventKind, Session, Token, TokenKind, User};

/// The scopes PlaatAuth knows, other requested scopes are ignored
const SUPPORTED_SCOPES: [&str; 5] = ["openid", "profile", "email", "groups", "offline_access"];

// MARK: Discovery
pub(crate) fn oidc_discovery(_: &Request, ctx: &Context) -> Result<Response> {
    let origin = &ctx.server_origin;
    Ok(Response::with_json(serde_json::json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/oauth/authorize"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "userinfo_endpoint": format!("{origin}/oauth/userinfo"),
        "revocation_endpoint": format!("{origin}/oauth/revoke"),
        "end_session_endpoint": format!("{origin}/oauth/logout"),
        "jwks_uri": format!("{origin}/oauth/jwks"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "scopes_supported": SUPPORTED_SCOPES,
        "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"],
        "revocation_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"],
        "code_challenge_methods_supported": ["S256"],
        "claims_supported": [
            "iss", "sub", "aud", "exp", "iat", "auth_time", "nonce", "azp", "at_hash", "amr",
            "name", "preferred_username", "email", "email_verified", "groups"
        ],
        "authorization_response_iss_parameter_supported": true,
        "request_parameter_supported": false,
        "request_uri_parameter_supported": false,
        "claims_parameter_supported": false,
    })))
}

pub(crate) fn oidc_jwks(_: &Request, ctx: &Context) -> Result<Response> {
    Ok(Response::with_json(ctx.signing_keys.jwks()))
}

// MARK: Authorize
#[derive(Default, Deserialize, Serialize)]
pub(crate) struct AuthorizeParams {
    client_id: Option<String>,
    redirect_uri: Option<String>,
    response_type: Option<String>,
    response_mode: Option<String>,
    scope: Option<String>,
    state: Option<String>,
    nonce: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    prompt: Option<String>,
    max_age: Option<i64>,
    #[serde(skip_serializing)]
    request: Option<String>,
    #[serde(skip_serializing)]
    request_uri: Option<String>,
}

/// Request parameters from the query of a GET or the form body of a POST. Repeated parameters
/// are refused by the parser.
fn request_params<T: serde::de::DeserializeOwned + Default>(req: &Request) -> Option<T> {
    if req.method == Method::Post {
        let content_type = req.headers.get("Content-Type").unwrap_or_default();
        if !content_type.starts_with("application/x-www-form-urlencoded") {
            return None;
        }
        serde_urlencoded::from_bytes(req.body.as_deref().unwrap_or_default()).ok()
    } else {
        match req.url.query() {
            Some(query) => serde_urlencoded::from_str(query).ok(),
            None => Some(T::default()),
        }
    }
}

/// Add query parameters to a URL that may already have a query
pub(crate) fn with_query(url: &str, params: &[(&str, &str)]) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!(
        "{url}{separator}{}",
        serde_urlencoded::to_string(params).expect("Can't encode query")
    )
}

fn plain_error(message: &str) -> Response {
    Response::with_status(Status::BadRequest)
        .header("Content-Type", "text/plain")
        .body(message.to_string())
}

pub(crate) fn oidc_authorize(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(params) = request_params::<AuthorizeParams>(req) else {
        return Ok(plain_error("Invalid authorization request"));
    };

    // Errors about the client or redirect URI are never redirected
    let Some(app) = params
        .client_id
        .as_deref()
        .map(|client_id| {
            find_app(
                &ctx.database,
                "client_id = ? AND kind = 0",
                client_id.to_string(),
            )
        })
        .transpose()?
        .flatten()
    else {
        return Ok(plain_error("Unknown client"));
    };
    let Some(redirect_uri) = params
        .redirect_uri
        .as_deref()
        .filter(|uri| app.redirect_uris().any(|registered| registered == *uri))
    else {
        return Ok(plain_error("Invalid redirect URI"));
    };

    let issuer = &ctx.server_origin;
    let state = params.state.as_deref();
    let error = |code: &str, description: &str| -> Result<Response> {
        let mut query = vec![
            ("error", code),
            ("error_description", description),
            ("iss", issuer.as_str()),
        ];
        if let Some(state) = state {
            query.push(("state", state));
        }
        Ok(redirect(with_query(redirect_uri, &query)))
    };

    if params.request.is_some() {
        return error("request_not_supported", "Request objects are not supported");
    }
    if params.request_uri.is_some() {
        return error(
            "request_uri_not_supported",
            "Request URIs are not supported",
        );
    }
    if params.response_type.as_deref() != Some("code") {
        return error(
            "unsupported_response_type",
            "Only the code response type is supported",
        );
    }
    if params
        .response_mode
        .as_deref()
        .is_some_and(|mode| mode != "query")
    {
        return error(
            "invalid_request",
            "Only the query response mode is supported",
        );
    }
    if state.is_some_and(|state| state.len() > 2048)
        || params
            .nonce
            .as_deref()
            .is_some_and(|nonce| nonce.len() > 512)
    {
        return error("invalid_request", "State or nonce is too long");
    }
    let scope = params
        .scope
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .filter(|scope| SUPPORTED_SCOPES.contains(scope))
        .collect::<Vec<_>>();
    if !scope.contains(&"openid") {
        return error("invalid_scope", "The openid scope is required");
    }

    // PKCE: only S256, required for public clients
    let code_challenge = match (
        &params.code_challenge,
        params.code_challenge_method.as_deref(),
    ) {
        (Some(challenge), Some("S256")) if is_code_challenge(challenge) => Some(challenge.clone()),
        (Some(_), _) => {
            return error(
                "invalid_request",
                "Only valid S256 code challenges are supported",
            );
        }
        (None, Some(_)) => {
            return error(
                "invalid_request",
                "Code challenge method without code challenge",
            );
        }
        (None, None) if app.is_public_client() => {
            return error("invalid_request", "Public clients must use PKCE");
        }
        (None, None) => None,
    };

    let prompt = params
        .prompt
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>();
    if prompt.contains(&"none") && prompt.len() > 1 {
        return error("invalid_request", "prompt=none can't be combined");
    }

    // Log in when there is no session, the client asks for it or the login is too old
    let session = lookup_session(req, ctx)?;
    let too_old = |session: &Session| {
        params.max_age.is_some_and(|max_age| {
            Timestamp::now().as_second() - session.created_at.as_second() > max_age.max(0)
        })
    };
    let (session, user) = match session {
        Some((session, user)) if !prompt.contains(&"login") && !too_old(&session) => {
            (session, user)
        }
        _ if prompt.contains(&"none") => return error("login_required", "Login required"),
        _ => {
            // Come back without the prompt and max_age that asked for this login
            let next = format!(
                "/oauth/authorize?{}",
                serde_urlencoded::to_string(AuthorizeParams {
                    prompt: None,
                    max_age: None,
                    request: None,
                    request_uri: None,
                    ..params
                })?
            );
            return Ok(redirect(format!(
                "/login?{}",
                serde_urlencoded::to_string([("next", next.as_str()), ("force", "1")])?
            )));
        }
    };

    let ip_address = client_ip(req, ctx);
    if !can_access(&ctx.database, app.id, user.id)? {
        log_event(
            &ctx.database,
            EventKind::AccessDenied,
            Some(user.id),
            Some(app.id),
            &ip_address,
            None,
        )?;
        if prompt.contains(&"none") {
            return error("access_denied", "Access denied");
        }
        return Ok(redirect(format!(
            "/denied?{}",
            serde_urlencoded::to_string([("app", app.name.as_str())])?
        )));
    }

    // Hand out a one-time code
    let code = random_token();
    let now = Timestamp::now();
    let auth_code = AuthCode {
        id: Uuid::now_v7(),
        code_hash: hash_token(&code),
        app_id: app.id,
        user_id: user.id,
        session_id: session.id,
        redirect_uri: redirect_uri.to_string(),
        scope: scope.join(" "),
        nonce: params.nonce.clone(),
        code_challenge,
        auth_time: session.created_at,
        mfa: session.mfa,
        expires_at: now + Duration::from_secs(AUTH_CODE_EXPIRY_SECONDS),
        used_at: None,
        created_at: now,
    };
    insert_auth_code(ctx, &auth_code)?;
    log_event(
        &ctx.database,
        EventKind::AppAuthorized,
        Some(user.id),
        Some(app.id),
        &ip_address,
        None,
    )?;

    let mut query = vec![("code", code.as_str()), ("iss", issuer.as_str())];
    if let Some(state) = state {
        query.push(("state", state));
    }
    Ok(redirect(with_query(redirect_uri, &query)))
}

pub(crate) fn insert_auth_code(ctx: &Context, auth_code: &AuthCode) -> Result<()> {
    ctx.database.execute(
        format!(
            "INSERT INTO auth_codes ({}) VALUES ({})",
            AuthCode::columns(),
            AuthCode::values()
        ),
        auth_code.clone(),
    )?;
    Ok(())
}

/// Use a one-time code of the app, returns it when valid. A code that was already used revokes
/// every token issued for it, as it may have leaked.
pub(crate) fn use_auth_code(
    ctx: &Context,
    app: &App,
    code: &str,
    ip_address: &str,
) -> Result<Option<AuthCode>> {
    let Some(auth_code) = ctx.database.query_first::<AuthCode>(
        format!(
            "SELECT {} FROM auth_codes WHERE code_hash = ? LIMIT 1",
            AuthCode::columns()
        ),
        hash_token(code),
    )?
    else {
        return Ok(None);
    };
    // A code of another app is refused without using it up, so a leaked code can't be burned
    if auth_code.app_id != app.id {
        return Ok(None);
    }
    let claimed = ctx.database.execute(
        "UPDATE auth_codes SET used_at = ? WHERE id = ? AND used_at IS NULL",
        (Timestamp::now(), auth_code.id),
    )?;
    if claimed.affected_rows == 0 {
        revoke_grant(
            ctx,
            &auth_code.id,
            auth_code.user_id,
            auth_code.app_id,
            ip_address,
            "authorization code reused",
        )?;
        return Ok(None);
    }
    if auth_code.expires_at <= Timestamp::now() {
        return Ok(None);
    }
    Ok(Some(auth_code))
}

fn revoke_grant(
    ctx: &Context,
    grant_id: &Uuid,
    user_id: Uuid,
    app_id: Uuid,
    ip_address: &str,
    detail: &str,
) -> Result<()> {
    ctx.database
        .execute("DELETE FROM tokens WHERE grant_id = ?", *grant_id)?;
    log_event(
        &ctx.database,
        EventKind::TokenReuse,
        Some(user_id),
        Some(app_id),
        ip_address,
        Some(detail.to_string()),
    )
}

// MARK: Token
#[derive(Default, Deserialize)]
struct TokenParams {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    scope: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
}

fn oauth_error(status: Status, code: &str, description: &str) -> Response {
    let res = Response::with_status(status).json(serde_json::json!({
        "error": code,
        "error_description": description,
    }));
    if status == Status::Unauthorized {
        res.header("WWW-Authenticate", "Basic realm=\"PlaatAuth\"")
    } else {
        res
    }
}

/// Authenticate the client with client_secret_basic or client_secret_post, public clients only
/// send their client_id
fn authenticate_client(
    req: &Request,
    ctx: &Context,
    client_id: Option<&str>,
    client_secret: Option<&str>,
) -> Result<std::result::Result<App, Response>> {
    let invalid_client = || {
        Ok(Err(oauth_error(
            Status::Unauthorized,
            "invalid_client",
            "Client authentication failed",
        )))
    };
    let basic = req
        .headers
        .get("Authorization")
        .and_then(|header| header.strip_prefix("Basic "));
    let (client_id, client_secret) = match basic {
        Some(_) if client_secret.is_some() => {
            return Ok(Err(oauth_error(
                Status::BadRequest,
                "invalid_request",
                "Use one client authentication method",
            )));
        }
        Some(credentials) => {
            // The credentials are form encoded before base64 (RFC 6749 2.3.1)
            let decoded = BASE64_STANDARD
                .decode(credentials.trim())
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok());
            let Some((id, secret)) = decoded.as_deref().and_then(|value| value.split_once(':'))
            else {
                return invalid_client();
            };
            let decode = |value: &str| {
                serde_urlencoded::from_str::<Vec<(String, String)>>(&format!("v={value}"))
                    .ok()
                    .and_then(|mut pairs| pairs.pop())
                    .map(|(_, value)| value)
            };
            let (Some(id), Some(secret)) = (decode(id), decode(secret)) else {
                return invalid_client();
            };
            if client_id.is_some_and(|body_id| body_id != id) {
                return invalid_client();
            }
            (id, Some(secret))
        }
        None => match client_id {
            Some(id) => (id.to_string(), client_secret.map(str::to_string)),
            None => return invalid_client(),
        },
    };

    let Some(app) = find_app(&ctx.database, "client_id = ? AND kind = 0", client_id)? else {
        return invalid_client();
    };
    match (&app.client_secret_hash, client_secret) {
        (Some(stored), Some(secret)) if ct_eq(&hash_token(&secret), stored) => Ok(Ok(app)),
        (None, None) => Ok(Ok(app)),
        _ => invalid_client(),
    }
}

pub(crate) fn oidc_token(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(params) = request_params::<TokenParams>(req).filter(|_| req.method == Method::Post)
    else {
        return Ok(oauth_error(
            Status::BadRequest,
            "invalid_request",
            "Invalid token request",
        ));
    };
    let app = match authenticate_client(
        req,
        ctx,
        params.client_id.as_deref(),
        params.client_secret.as_deref(),
    )? {
        Ok(app) => app,
        Err(res) => return Ok(res),
    };
    let ip_address = client_ip(req, ctx);
    let invalid_grant = || {
        Ok(oauth_error(
            Status::BadRequest,
            "invalid_grant",
            "Invalid or expired grant",
        ))
    };

    match params.grant_type.as_deref() {
        Some("authorization_code") => {
            let (Some(code), Some(redirect_uri)) = (&params.code, &params.redirect_uri) else {
                return Ok(oauth_error(
                    Status::BadRequest,
                    "invalid_request",
                    "Missing code or redirect_uri",
                ));
            };
            let Some(auth_code) = use_auth_code(ctx, &app, code, &ip_address)? else {
                return invalid_grant();
            };
            if auth_code.redirect_uri != *redirect_uri {
                return invalid_grant();
            }
            // A code with a challenge needs its verifier, a code without one refuses a verifier
            let pkce_ok = match (&auth_code.code_challenge, &params.code_verifier) {
                (Some(challenge), Some(verifier)) => {
                    is_code_verifier(verifier) && ct_eq(&code_challenge(verifier), challenge)
                }
                (None, None) => true,
                _ => false,
            };
            if !pkce_ok {
                return invalid_grant();
            }
            let Some(user) = grant_user(ctx, &app, auth_code.user_id)? else {
                return invalid_grant();
            };
            let grant = Grant {
                id: auth_code.id,
                scope: auth_code.scope,
                auth_time: auth_code.auth_time,
                mfa: auth_code.mfa,
                nonce: auth_code.nonce,
            };
            token_response(ctx, &app, &user, grant)
        }
        Some("refresh_token") => {
            let Some(refresh_token) = &params.refresh_token else {
                return Ok(oauth_error(
                    Status::BadRequest,
                    "invalid_request",
                    "Missing refresh_token",
                ));
            };
            let Some(token) = ctx.database.query_first::<Token>(
                format!(
                    "SELECT {} FROM tokens WHERE token_hash = ? AND kind = 1 LIMIT 1",
                    Token::columns()
                ),
                hash_token(refresh_token),
            )?
            else {
                return invalid_grant();
            };
            if token.app_id != app.id {
                return invalid_grant();
            }
            // Rotation: a refresh token works once, using it again revokes its whole grant
            let claimed = ctx.database.execute(
                "UPDATE tokens SET used_at = ? WHERE id = ? AND used_at IS NULL",
                (Timestamp::now(), token.id),
            )?;
            if claimed.affected_rows == 0 {
                revoke_grant(
                    ctx,
                    &token.grant_id,
                    token.user_id,
                    app.id,
                    &ip_address,
                    "refresh token reused",
                )?;
                return invalid_grant();
            }
            if token.expires_at <= Timestamp::now() {
                return invalid_grant();
            }
            let Some(user) = grant_user(ctx, &app, token.user_id)? else {
                return invalid_grant();
            };
            // A refresh may narrow the scope, never widen it
            let scope = match &params.scope {
                Some(requested) => {
                    let granted = token.scope.split_whitespace().collect::<Vec<_>>();
                    if !requested
                        .split_whitespace()
                        .all(|scope| granted.contains(&scope))
                    {
                        return Ok(oauth_error(
                            Status::BadRequest,
                            "invalid_scope",
                            "Scope exceeds the grant",
                        ));
                    }
                    requested.split_whitespace().collect::<Vec<_>>().join(" ")
                }
                None => token.scope,
            };
            let grant = Grant {
                id: token.grant_id,
                scope,
                auth_time: token.auth_time,
                mfa: token.mfa,
                nonce: None,
            };
            token_response(ctx, &app, &user, grant)
        }
        _ => Ok(oauth_error(
            Status::BadRequest,
            "unsupported_grant_type",
            "Unsupported grant type",
        )),
    }
}

/// The user of a grant when still active with access to the app, users that lost access get no
/// new tokens
fn grant_user(ctx: &Context, app: &App, user_id: Uuid) -> Result<Option<User>> {
    let user = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE id = ? AND active = 1 LIMIT 1",
            User::columns()
        ),
        user_id,
    )?;
    Ok(match user {
        Some(user) if can_access(&ctx.database, app.id, user.id)? => Some(user),
        _ => None,
    })
}

struct Grant {
    id: Uuid,
    scope: String,
    auth_time: Timestamp,
    mfa: bool,
    nonce: Option<String>,
}

#[derive(Serialize)]
struct TokenResponse {
    access_token: String,
    token_type: &'static str,
    expires_in: u64,
    scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
}

fn insert_token(
    ctx: &Context,
    app: &App,
    user: &User,
    grant: &Grant,
    kind: TokenKind,
) -> Result<String> {
    let token = random_token();
    let now = Timestamp::now();
    let expiry = match kind {
        TokenKind::Access => ACCESS_TOKEN_EXPIRY_SECONDS,
        TokenKind::Refresh => REFRESH_TOKEN_EXPIRY_SECONDS,
    };
    let row = Token {
        id: Uuid::now_v7(),
        token_hash: hash_token(&token),
        kind,
        grant_id: grant.id,
        app_id: app.id,
        user_id: user.id,
        scope: grant.scope.clone(),
        auth_time: grant.auth_time,
        mfa: grant.mfa,
        expires_at: now + Duration::from_secs(expiry),
        used_at: None,
        created_at: now,
    };
    ctx.database.execute(
        format!(
            "INSERT INTO tokens ({}) VALUES ({})",
            Token::columns(),
            Token::values()
        ),
        row,
    )?;
    Ok(token)
}

fn token_response(ctx: &Context, app: &App, user: &User, grant: Grant) -> Result<Response> {
    let scopes = grant.scope.split_whitespace().collect::<Vec<_>>();
    let access_token = insert_token(ctx, app, user, &grant, TokenKind::Access)?;
    let refresh_token = scopes
        .contains(&"offline_access")
        .then(|| insert_token(ctx, app, user, &grant, TokenKind::Refresh))
        .transpose()?;

    let id_token = if scopes.contains(&"openid") {
        let now = Timestamp::now().as_second();
        let client_id = app.client_id.clone().unwrap_or_default();
        let at_hash = Sha256::digest(access_token.as_bytes());
        let mut claims = user_claims(ctx, app, user, &scopes)?;
        claims.insert("iss".to_string(), ctx.server_origin.clone().into());
        claims.insert("aud".to_string(), client_id.clone().into());
        claims.insert("azp".to_string(), client_id.into());
        claims.insert("iat".to_string(), now.into());
        claims.insert(
            "exp".to_string(),
            (now + ACCESS_TOKEN_EXPIRY_SECONDS as i64).into(),
        );
        claims.insert("auth_time".to_string(), grant.auth_time.as_second().into());
        claims.insert(
            "at_hash".to_string(),
            BASE64_URL_SAFE_NO_PAD.encode(&at_hash[..16]).into(),
        );
        let amr = if grant.mfa {
            vec!["pwd", "otp", "mfa"]
        } else {
            vec!["pwd"]
        };
        claims.insert("amr".to_string(), amr.into());
        if let Some(nonce) = &grant.nonce {
            claims.insert("nonce".to_string(), nonce.clone().into());
        }
        Some(ctx.signing_keys.sign_jwt(&claims)?)
    } else {
        None
    };

    Ok(Response::with_json(TokenResponse {
        access_token,
        token_type: "Bearer",
        expires_in: ACCESS_TOKEN_EXPIRY_SECONDS,
        scope: grant.scope,
        id_token,
        refresh_token,
    })
    .header("Pragma", "no-cache"))
}

/// The standard claims of a user for the granted scopes
fn user_claims(
    ctx: &Context,
    app: &App,
    user: &User,
    scopes: &[&str],
) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut claims = serde_json::Map::new();
    claims.insert("sub".to_string(), app.subject(user).into());
    if scopes.contains(&"profile") {
        claims.insert("name".to_string(), user.name.clone().into());
        claims.insert(
            "preferred_username".to_string(),
            user.username.clone().into(),
        );
    }
    if scopes.contains(&"email") {
        claims.insert("email".to_string(), user.email.clone().into());
        claims.insert(
            "email_verified".to_string(),
            user.email_verified_at.is_some().into(),
        );
    }
    // Many apps only ask for profile and read groups for their admin role, so it brings them too
    if scopes.contains(&"groups") || scopes.contains(&"profile") {
        let groups = ctx
            .database
            .query::<String>(
                "SELECT name FROM groups WHERE id IN (SELECT group_id FROM group_users WHERE user_id = ?) ORDER BY name",
                user.id,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        claims.insert("groups".to_string(), groups.into());
    }
    Ok(claims)
}

// MARK: Userinfo
fn bearer_error(status: Status, error: &str) -> Response {
    Response::with_status(status).header(
        "WWW-Authenticate",
        format!("Bearer realm=\"PlaatAuth\", error=\"{error}\""),
    )
}

pub(crate) fn oidc_userinfo(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(access_token) = req
        .headers
        .get("Authorization")
        .and_then(|header| header.strip_prefix("Bearer "))
    else {
        return Ok(bearer_error(Status::Unauthorized, "invalid_token"));
    };
    let Some(token) = ctx.database.query_first::<Token>(
        format!(
            "SELECT {} FROM tokens WHERE token_hash = ? AND kind = 0 AND expires_at > ? LIMIT 1",
            Token::columns()
        ),
        (hash_token(access_token.trim()), Timestamp::now()),
    )?
    else {
        return Ok(bearer_error(Status::Unauthorized, "invalid_token"));
    };
    let scopes = token.scope.split_whitespace().collect::<Vec<_>>();
    if !scopes.contains(&"openid") {
        return Ok(bearer_error(Status::Forbidden, "insufficient_scope"));
    }
    let Some(app) = find_app(&ctx.database, "id = ?", token.app_id)? else {
        return Ok(bearer_error(Status::Unauthorized, "invalid_token"));
    };
    let Some(user) = grant_user(ctx, &app, token.user_id)? else {
        return Ok(bearer_error(Status::Unauthorized, "invalid_token"));
    };
    Ok(Response::with_json(user_claims(ctx, &app, &user, &scopes)?))
}

// MARK: Revoke
#[derive(Default, Deserialize)]
struct RevokeParams {
    token: Option<String>,
    #[allow(dead_code)]
    token_type_hint: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
}

pub(crate) fn oidc_revoke(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(params) = request_params::<RevokeParams>(req).filter(|_| req.method == Method::Post)
    else {
        return Ok(oauth_error(
            Status::BadRequest,
            "invalid_request",
            "Invalid revocation request",
        ));
    };
    let app = match authenticate_client(
        req,
        ctx,
        params.client_id.as_deref(),
        params.client_secret.as_deref(),
    )? {
        Ok(app) => app,
        Err(res) => return Ok(res),
    };
    let Some(token) = params.token else {
        return Ok(oauth_error(
            Status::BadRequest,
            "invalid_request",
            "Missing token",
        ));
    };
    // Revoking a refresh token revokes its whole grant, unknown tokens are no error (RFC 7009)
    let found = ctx.database.query_first::<(Uuid, TokenKind)>(
        "SELECT grant_id, kind FROM tokens WHERE token_hash = ? AND app_id = ? LIMIT 1",
        (hash_token(&token), app.id),
    )?;
    match found {
        Some((grant_id, TokenKind::Refresh)) => {
            ctx.database
                .execute("DELETE FROM tokens WHERE grant_id = ?", grant_id)?;
        }
        Some((_, TokenKind::Access)) => {
            ctx.database.execute(
                "DELETE FROM tokens WHERE token_hash = ?",
                hash_token(&token),
            )?;
        }
        None => {}
    }
    Ok(Response::with_status(Status::Ok))
}

// MARK: End session
#[derive(Default, Deserialize)]
struct EndSessionParams {
    id_token_hint: Option<String>,
    client_id: Option<String>,
    post_logout_redirect_uri: Option<String>,
    state: Option<String>,
}

/// The URL to return to after a logout: only on an origin of the app's redirect URIs, so it
/// can't be used as an open redirect
pub(crate) fn post_logout_redirect(app: &App, uri: &str, state: Option<&str>) -> Option<String> {
    let allowed = app.kind == AppKind::Oidc
        && uri.len() <= 2048
        && url::Url::parse(uri).is_ok_and(|url| url.fragment().is_none())
        && url_origin(uri).is_some_and(|origin| app.has_redirect_origin(&origin));
    allowed.then(|| match state {
        Some(state) => with_query(uri, &[("state", state)]),
        None => uri.to_string(),
    })
}

pub(crate) fn oidc_end_session(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(params) = request_params::<EndSessionParams>(req) else {
        return Ok(plain_error("Invalid logout request"));
    };
    // The app is the client_id or the audience of an ID token PlaatAuth signed
    let client_id = params.client_id.clone().or_else(|| {
        let claims = ctx
            .signing_keys
            .verify_jwt(params.id_token_hint.as_deref()?)?;
        claims["aud"].as_str().map(str::to_string)
    });
    let app = client_id
        .map(|client_id| find_app(&ctx.database, "client_id = ?", client_id))
        .transpose()?
        .flatten();
    let (Some(app), Some(uri)) = (app, params.post_logout_redirect_uri) else {
        return Ok(redirect(if lookup_session(req, ctx)?.is_some() {
            "/logout"
        } else {
            "/"
        }));
    };
    let Some(redirect_url) = post_logout_redirect(&app, &uri, params.state.as_deref()) else {
        return Ok(plain_error("Invalid post_logout_redirect_uri"));
    };

    // With a session the user confirms the logout on the logout page, which checks the URI again
    if lookup_session(req, ctx)?.is_some() {
        let client_id = app.client_id.unwrap_or_default();
        let mut query = vec![
            ("client_id", client_id.as_str()),
            ("post_logout_redirect_uri", uri.as_str()),
        ];
        query.extend(params.state.as_deref().map(|state| ("state", state)));
        return Ok(redirect(with_query("/logout", &query)));
    }
    Ok(redirect(redirect_url))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::verify_test_jwt;
    use crate::router;
    use crate::test_utils::*;

    const REDIRECT_URI: &str = "https://notes.example.com/auth/callback";
    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

    fn authorize(router: &Router<Context>, token: Option<&str>, query: &str) -> Response {
        let mut req = Request::get(format!("http://localhost/oauth/authorize?{query}"));
        if let Some(token) = token {
            req = req.header("Cookie", session_cookie(token));
        }
        router.handle(&req)
    }

    /// A user with a session that may use the app
    fn user_with_access(ctx: &Context, client: &TestClient) -> (User, String) {
        let (user, token) = create_test_user_with_session(ctx);
        bind_app_to_user(ctx, client.id, user.id);
        (user, token)
    }

    fn location_params(res: &Response) -> std::collections::HashMap<String, String> {
        let location = res.headers.get("Location").expect("redirect");
        let query = location
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default();
        serde_urlencoded::from_str(query).unwrap()
    }

    fn token_request(
        router: &Router<Context>,
        client: &TestClient,
        form: &[(&str, &str)],
    ) -> Response {
        let mut form = form.to_vec();
        form.push(("client_id", &client.client_id));
        if let Some(secret) = &client.secret {
            form.push(("client_secret", secret));
        }
        router.handle(&Request::post("http://localhost/oauth/token").urlencoded(&form))
    }

    fn get_code(router: &Router<Context>, client: &TestClient, token: &str, extra: &str) -> String {
        let res = authorize(
            router,
            Some(token),
            &format!(
                "client_id={}&redirect_uri={}&response_type=code&scope=openid%20email%20profile{extra}",
                client.client_id,
                urlencode(REDIRECT_URI)
            ),
        );
        assert_eq!(
            res.status,
            Status::Found,
            "{}",
            String::from_utf8_lossy(&res.body)
        );
        location_params(&res)
            .remove("code")
            .expect("code in redirect")
    }

    #[test]
    fn test_discovery_and_jwks() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let res = router.handle(&Request::get(
            "http://localhost/.well-known/openid-configuration",
        ));
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.headers.get("Access-Control-Allow-Origin"), Some("*"));
        let discovery = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        assert_eq!(discovery["issuer"], "http://localhost");
        assert_eq!(discovery["token_endpoint"], "http://localhost/oauth/token");
        assert_eq!(
            discovery["code_challenge_methods_supported"],
            serde_json::json!(["S256"])
        );

        let res = router.handle(&Request::get("http://localhost/oauth/jwks"));
        let jwks = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        assert_eq!(jwks["keys"][0]["alg"], "RS256");
    }

    #[test]
    fn test_authorize_rejects_unknown_client_and_redirect_uri_without_redirecting() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (_, token) = create_test_user_with_session(&ctx);

        let res = authorize(
            &router,
            Some(&token),
            "client_id=unknown&redirect_uri=https%3A%2F%2Fevil.example.com&response_type=code&scope=openid",
        );
        assert_eq!(res.status, Status::BadRequest);
        assert!(res.headers.get("Location").is_none());

        for redirect_uri in [
            "https://evil.example.com/",
            "https://notes.example.com/auth/callback/../x",
            "https://notes.example.com/auth/callbackx",
        ] {
            let res = authorize(
                &router,
                Some(&token),
                &format!(
                    "client_id={}&redirect_uri={}&response_type=code&scope=openid",
                    client.client_id,
                    urlencode(redirect_uri)
                ),
            );
            assert_eq!(res.status, Status::BadRequest, "{redirect_uri}");
            assert!(res.headers.get("Location").is_none());
        }

        // Repeated parameters are refused
        let res = authorize(
            &router,
            Some(&token),
            &format!(
                "client_id={0}&client_id={0}&redirect_uri={1}&response_type=code&scope=openid",
                client.client_id,
                urlencode(REDIRECT_URI)
            ),
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_authorize_errors_redirect_to_client() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let public = insert_test_oidc_app(&ctx, "public", true);
        let (_, token) = user_with_access(&ctx, &client);
        let query = |client: &TestClient, extra: &str| {
            format!(
                "client_id={}&redirect_uri={}&state=xyz{extra}",
                client.client_id,
                urlencode(REDIRECT_URI)
            )
        };

        for (client, extra, error) in [
            (
                &client,
                "&response_type=token&scope=openid",
                "unsupported_response_type",
            ),
            (&client, "&response_type=code&scope=email", "invalid_scope"),
            (
                &client,
                "&response_type=code&scope=openid&code_challenge=abc&code_challenge_method=plain",
                "invalid_request",
            ),
            (
                &client,
                "&response_type=code&scope=openid&request=jwt",
                "request_not_supported",
            ),
            (
                &public,
                "&response_type=code&scope=openid",
                "invalid_request",
            ),
        ] {
            let res = authorize(&router, Some(&token), &query(client, extra));
            assert_eq!(res.status, Status::Found);
            let params = location_params(&res);
            assert_eq!(params["error"], error, "{extra}");
            assert_eq!(params["state"], "xyz");
            assert_eq!(params["iss"], ctx.server_origin);
        }

        // prompt=none without session
        let res = authorize(
            &router,
            None,
            &query(&client, "&response_type=code&scope=openid&prompt=none"),
        );
        assert_eq!(location_params(&res)["error"], "login_required");
    }

    #[test]
    fn test_authorize_without_session_redirects_to_login() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let res = authorize(
            &router,
            None,
            &format!(
                "client_id={}&redirect_uri={}&response_type=code&scope=openid&prompt=login&state=s",
                client.client_id,
                urlencode(REDIRECT_URI)
            ),
        );
        let location = res.headers.get("Location").unwrap();
        assert!(location.starts_with("/login?next=%2Foauth%2Fauthorize%3F"));
        // The prompt that asked for the login is dropped, so the login doesn't loop
        assert!(!location.contains("prompt"));
        assert!(location.contains("state%3Ds"));
    }

    #[test]
    fn test_authorize_needs_binding() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let group = insert_test_group(&ctx, "admins", &[]);
        bind_app_to_group(&ctx, client.id, group);
        let (user, token) = create_test_user_with_session(&ctx);
        let query = format!(
            "client_id={}&redirect_uri={}&response_type=code&scope=openid",
            client.client_id,
            urlencode(REDIRECT_URI)
        );

        let res = authorize(&router, Some(&token), &query);
        assert!(
            res.headers
                .get("Location")
                .unwrap()
                .starts_with("/denied?app=")
        );
        add_user_to_group(&ctx, group, user.id);
        let res = authorize(&router, Some(&token), &query);
        assert!(location_params(&res).contains_key("code"));
    }

    #[test]
    fn test_code_exchange_needs_access() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (user, token) = user_with_access(&ctx, &client);

        // Access removed between the authorization and the code exchange
        let code = get_code(&router, &client, &token, "");
        ctx.database
            .execute("DELETE FROM app_bindings WHERE user_id = ?", user.id)
            .unwrap();
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_full_code_flow_with_id_token_and_userinfo() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (user, token) = user_with_access(&ctx, &client);
        insert_test_group(&ctx, "admins", &[user.id]);

        let code = get_code(&router, &client, &token, "&nonce=n-0S6_WzA2Mj");
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(
            res.status,
            Status::Ok,
            "{}",
            String::from_utf8_lossy(&res.body)
        );
        assert_eq!(res.headers.get("Cache-Control"), Some("no-store"));
        let tokens = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        assert_eq!(tokens["token_type"], "Bearer");
        assert!(tokens.get("refresh_token").is_none());

        let claims = verify_test_jwt(tokens["id_token"].as_str().unwrap());
        assert_eq!(claims["iss"], ctx.server_origin);
        assert_eq!(claims["aud"], client.client_id);
        assert_eq!(claims["sub"], user.subject);
        assert_eq!(claims["name"], user.name);
        assert!(claims.get("given_name").is_none());
        assert_eq!(claims["nonce"], "n-0S6_WzA2Mj");
        assert_eq!(claims["email"], user.email);
        assert_eq!(claims["email_verified"], false);
        assert_eq!(claims["groups"], serde_json::json!(["admins"]));
        assert_eq!(
            claims["at_hash"],
            BASE64_URL_SAFE_NO_PAD
                .encode(&Sha256::digest(tokens["access_token"].as_str().unwrap().as_bytes())[..16])
        );

        let userinfo = |access_token: &str| {
            router
                .handle(&Request::get("http://localhost/oauth/userinfo").bearer_auth(access_token))
        };
        let res = userinfo(tokens["access_token"].as_str().unwrap());
        assert_eq!(res.status, Status::Ok);
        let info = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        assert_eq!(info["preferred_username"], user.username);
        assert_eq!(userinfo("invalid").status, Status::Unauthorized);

        // Losing access to the app ends the access of its tokens
        ctx.database
            .execute("DELETE FROM app_bindings WHERE app_id = ?", client.id)
            .unwrap();
        assert_eq!(
            userinfo(tokens["access_token"].as_str().unwrap()).status,
            Status::Unauthorized
        );
        bind_app_to_user(&ctx, client.id, user.id);

        // The code works once, using it again revokes the tokens it gave
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);
        assert_eq!(
            userinfo(tokens["access_token"].as_str().unwrap()).status,
            Status::Unauthorized
        );
    }

    #[test]
    fn test_token_client_authentication() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let other = insert_test_oidc_app(&ctx, "other", false);
        let (_, token) = user_with_access(&ctx, &client);

        // Wrong secret
        let code = get_code(&router, &client, &token, "");
        let wrong = TestClient {
            secret: Some("wrong".to_string()),
            ..client.clone()
        };
        let res = token_request(
            &router,
            &wrong,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(res.status, Status::Unauthorized);

        // Another client can't use the code
        let code = get_code(&router, &client, &token, "");
        let res = token_request(
            &router,
            &other,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);

        // client_secret_basic with form encoded credentials
        let code = get_code(&router, &client, &token, "");
        let basic = BASE64_STANDARD.encode(format!(
            "{}:{}",
            client.client_id,
            client.secret.clone().unwrap()
        ));
        let res = router.handle(
            &Request::post("http://localhost/oauth/token")
                .header("Authorization", format!("Basic {basic}"))
                .urlencoded(&[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("redirect_uri", REDIRECT_URI),
                ]),
        );
        assert_eq!(res.status, Status::Ok);

        // Wrong redirect URI
        let code = get_code(&router, &client, &token, "");
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", "https://notes.example.com/other"),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_pkce_public_client() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "public", true);
        let (_, token) = user_with_access(&ctx, &client);
        let pkce = format!("&code_challenge={CHALLENGE}&code_challenge_method=S256");

        let code = get_code(&router, &client, &token, &pkce);
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);

        let code = get_code(&router, &client, &token, &pkce);
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", "x".repeat(43).as_str()),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);

        let code = get_code(&router, &client, &token, &pkce);
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", VERIFIER),
            ],
        );
        assert_eq!(res.status, Status::Ok);
    }

    #[test]
    fn test_refresh_token_rotation_and_reuse() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (_, token) = user_with_access(&ctx, &client);

        let res = authorize(
            &router,
            Some(&token),
            &format!(
                "client_id={}&redirect_uri={}&response_type=code&scope=openid%20offline_access",
                client.client_id,
                urlencode(REDIRECT_URI)
            ),
        );
        let code = location_params(&res).remove("code").unwrap();
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        let first = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        let first_refresh = first["refresh_token"].as_str().unwrap().to_string();

        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &first_refresh),
            ],
        );
        assert_eq!(res.status, Status::Ok);
        let second = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        let second_refresh = second["refresh_token"].as_str().unwrap().to_string();
        assert_ne!(first_refresh, second_refresh);

        // Widening the scope is refused
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &second_refresh),
                ("scope", "openid email"),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);

        // Reusing the first refresh token revokes the whole grant
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &first_refresh),
            ],
        );
        assert_eq!(res.status, Status::BadRequest);
        let remaining = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM tokens", ())
            .unwrap();
        assert_eq!(remaining, 0);
        let reuse_events = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM events WHERE kind = 10", ())
            .unwrap();
        assert_eq!(reuse_events, 1);
    }

    #[test]
    fn test_subject_mode_username() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "forgejo", false);
        ctx.database
            .execute("UPDATE apps SET subject_mode = 1 WHERE id = ?", client.id)
            .unwrap();
        let (user, token) = user_with_access(&ctx, &client);
        let code = get_code(&router, &client, &token, "");
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        let tokens = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        assert_eq!(
            verify_test_jwt(tokens["id_token"].as_str().unwrap())["sub"],
            user.username
        );
    }

    #[test]
    fn test_revoke() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (_, token) = user_with_access(&ctx, &client);
        let code = get_code(&router, &client, &token, "");
        let res = token_request(
            &router,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", REDIRECT_URI),
            ],
        );
        let tokens = serde_json::from_slice::<serde_json::Value>(&res.body).unwrap();
        let access_token = tokens["access_token"].as_str().unwrap();

        let mut form = vec![
            ("token", access_token),
            ("client_id", client.client_id.as_str()),
        ];
        form.push(("client_secret", client.secret.as_deref().unwrap()));
        let res = router.handle(&Request::post("http://localhost/oauth/revoke").urlencoded(&form));
        assert_eq!(res.status, Status::Ok);
        let res = router
            .handle(&Request::get("http://localhost/oauth/userinfo").bearer_auth(access_token));
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_end_session() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let client = insert_test_oidc_app(&ctx, "notes", false);
        let (_, token) = user_with_access(&ctx, &client);
        let end_session = |query: String, token: Option<&str>| {
            let mut req = Request::get(format!("http://localhost/oauth/logout?{query}"));
            if let Some(token) = token {
                req = req.header("Cookie", session_cookie(token));
            }
            router
                .handle(&req)
                .headers
                .get("Location")
                .map(str::to_string)
        };
        let redirect = urlencode("https://notes.example.com/");

        // With a session the logout page asks first
        assert_eq!(
            end_session(
                format!(
                    "client_id={}&post_logout_redirect_uri={redirect}&state=a",
                    client.client_id
                ),
                Some(&token)
            ),
            Some(format!(
                "/logout?client_id={}&post_logout_redirect_uri={redirect}&state=a",
                client.client_id
            ))
        );

        // The app can come from a signed ID token
        let id_token = ctx
            .signing_keys
            .sign_jwt(&serde_json::json!({ "aud": client.client_id }))
            .unwrap();
        assert_eq!(
            end_session(
                format!("id_token_hint={id_token}&post_logout_redirect_uri={redirect}"),
                None
            ),
            Some("https://notes.example.com/".to_string())
        );
        let forged = format!("{}.AAAA", id_token.rsplit_once('.').unwrap().0);
        assert_eq!(
            end_session(
                format!("id_token_hint={forged}&post_logout_redirect_uri={redirect}"),
                None
            ),
            Some("/".to_string())
        );

        // Only origins of the app are followed, other URIs are an error and never redirected
        assert_eq!(
            end_session(
                format!(
                    "client_id={}&post_logout_redirect_uri={}",
                    client.client_id,
                    urlencode("https://evil.example.com/")
                ),
                None
            ),
            None
        );
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Forward auth for the Traefik forwardAuth middleware. A protected host gets its own host-only
//! session cookie through a one-time code, so the PlaatAuth session cookie never leaves the
//! PlaatAuth host. Forward auth sessions end with the PlaatAuth session they came from.

use std::time::Duration;

use jiff::Timestamp;
use serde::Deserialize;
use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::consts::{
    AUTH_CODE_EXPIRY_SECONDS, PROXY_CALLBACK_PATH, PROXY_LOGOUT_PATH, PROXY_SESSION_EXPIRY_SECONDS,
    PROXY_STATE_EXPIRY_SECONDS,
};
use crate::context::Context;
use crate::controllers::oidc::{insert_auth_code, use_auth_code};
use crate::controllers::{client_ip, redirect};
use crate::cookies::{
    clear_cookie, proxy_cookie_name, proxy_state_cookie_name, set_cookie, with_cookie,
};
use crate::crypto::{hash_token, random_token};
use crate::layers::lookup_session;
use crate::models::app::{can_access, find_app};
use crate::models::event::log_event;
use crate::models::{App, AuthCode, EventKind, ProxySession, User};

fn find_forward_auth_app(ctx: &Context, host: &str) -> Result<Option<App>> {
    find_app(
        &ctx.database,
        "host = ? AND kind = 1",
        host_without_port(host).to_lowercase(),
    )
}

/// The host without port, Traefik sends the Host header of the request, like `[::1]:8080`
fn host_without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if !port.contains(']') => name,
        _ => host,
    }
}

/// A path on the protected host to return to: absolute, without scheme or authority
fn safe_path(path: Option<&str>) -> String {
    match path {
        Some(path)
            if path.starts_with('/')
                && !path.starts_with("//")
                && !path.starts_with("/\\")
                && path.len() <= 2048
                && !path.chars().any(char::is_control)
                && !path.starts_with("/.plaatauth/") =>
        {
            path.to_string()
        }
        _ => "/".to_string(),
    }
}

/// Header values without control characters, so names can't inject headers
fn header_value(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}

// MARK: Traefik
pub(crate) fn forward_auth_traefik(req: &Request, ctx: &Context) -> Result<Response> {
    // The forwarded headers are only trusted from the proxy itself
    if !ctx.trusted_proxies.contains(&req.ip()) {
        return Ok(Response::with_status(Status::Forbidden));
    }
    let Some(host) = req.headers.get("X-Forwarded-Host") else {
        return Ok(Response::with_status(Status::Forbidden));
    };
    let Some(app) = find_forward_auth_app(ctx, host)? else {
        return Ok(Response::with_status(Status::Forbidden));
    };
    let secure = req.headers.get("X-Forwarded-Proto") != Some("http");
    let cookie_name = proxy_cookie_name(secure);
    let uri = req.headers.get("X-Forwarded-Uri").unwrap_or("/");
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));

    if path == PROXY_CALLBACK_PATH {
        return finish_login(req, ctx, &app, query, secure);
    }
    if path == PROXY_LOGOUT_PATH {
        if let Some(token) = req.cookie(cookie_name) {
            ctx.database.execute(
                "DELETE FROM proxy_sessions WHERE token_hash = ?",
                hash_token(token),
            )?;
        }
        return Ok(with_cookie(
            redirect(format!("{}/", ctx.server_origin)),
            clear_cookie(cookie_name, secure),
        ));
    }

    if let Some(user) = proxy_session_user(ctx, &app, req.cookie(cookie_name))? {
        let groups = ctx
            .database
            .query::<String>(
                "SELECT name FROM groups WHERE id IN (SELECT group_id FROM group_users WHERE user_id = ?) ORDER BY name",
                user.id,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Response::with_status(Status::Ok)
            .header("X-PlaatAuth-Username", header_value(&user.username))
            .header("X-PlaatAuth-Email", header_value(&user.email))
            .header("X-PlaatAuth-Name", header_value(&user.name))
            .header("X-PlaatAuth-Groups", header_value(&groups.join(","))));
    }

    // Browsers navigating get sent to log in, other requests are refused
    let method = req.headers.get("X-Forwarded-Method").unwrap_or("GET");
    if method != Method::Get.to_string() && method != Method::Head.to_string() {
        return Ok(Response::with_status(Status::Unauthorized));
    }
    // The state cookie on the host ties the login to this browser, so nobody can send somebody
    // else a callback link that logs them in as another user. An open login keeps its state, so
    // logging in from two tabs works
    let state_cookie = proxy_state_cookie_name(secure);
    let state = req
        .cookie(state_cookie)
        .filter(|state| state.len() <= 64)
        .map_or_else(random_token, str::to_string);
    let start = format!(
        "{}/forward-auth/start?{}",
        ctx.server_origin,
        serde_urlencoded::to_string([
            ("host", app.host.as_deref().unwrap_or_default()),
            ("path", uri),
            ("state", &state),
        ])?
    );
    Ok(with_cookie(
        redirect(start),
        set_cookie(state_cookie, &state, PROXY_STATE_EXPIRY_SECONDS, secure),
    ))
}

/// The user of a valid forward auth session for the app, who may still use it
fn proxy_session_user(ctx: &Context, app: &App, token: Option<&str>) -> Result<Option<User>> {
    let Some(token) = token else {
        return Ok(None);
    };
    let Some(session) = ctx
        .database
        .query_first::<ProxySession>(
            format!(
                "SELECT {} FROM proxy_sessions WHERE token_hash = ? AND app_id = ? AND expires_at > ? LIMIT 1",
                ProxySession::columns()
            ),
            (hash_token(token), app.id, Timestamp::now()),
        )?
    else {
        return Ok(None);
    };
    let Some(user) = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE id = ? AND active = 1 LIMIT 1",
            User::columns()
        ),
        session.user_id,
    )?
    else {
        return Ok(None);
    };
    // Access is checked on every request, so removed group members lose it right away
    Ok(can_access(&ctx.database, app.id, user.id)?.then_some(user))
}

#[derive(Default, Deserialize)]
struct CallbackParams {
    code: Option<String>,
}

fn finish_login(
    req: &Request,
    ctx: &Context,
    app: &App,
    query: &str,
    secure: bool,
) -> Result<Response> {
    let code = serde_urlencoded::from_str::<CallbackParams>(query)
        .ok()
        .and_then(|params| params.code);
    let auth_code = match code {
        Some(code) => use_auth_code(ctx, app, &code, &client_ip(req, ctx))?,
        None => None,
    };
    // The code must come back to the browser that started the login
    let state_cookie = proxy_state_cookie_name(secure);
    let state_hash = req.cookie(state_cookie).map(hash_token);
    let Some(auth_code) = auth_code.filter(|code| code.nonce.is_some() && code.nonce == state_hash)
    else {
        return Ok(Response::with_status(Status::BadRequest)
            .header("Content-Type", "text/plain")
            .body("Invalid or expired login, open the app again"));
    };

    let token = random_token();
    let now = Timestamp::now();
    let session = ProxySession {
        id: Uuid::now_v7(),
        token_hash: hash_token(&token),
        app_id: app.id,
        user_id: auth_code.user_id,
        session_id: auth_code.session_id,
        expires_at: now + Duration::from_secs(PROXY_SESSION_EXPIRY_SECONDS),
        created_at: now,
    };
    ctx.database.execute(
        format!(
            "INSERT INTO proxy_sessions ({}) VALUES ({})",
            ProxySession::columns(),
            ProxySession::values()
        ),
        session,
    )?;
    // Traefik resolves a relative location against the address of PlaatAuth, so it is absolute
    let scheme = if secure { "https" } else { "http" };
    let host = app.host.as_deref().unwrap_or_default();
    Ok(with_cookie(
        with_cookie(
            redirect(format!("{scheme}://{host}{}", auth_code.redirect_uri)),
            set_cookie(
                proxy_cookie_name(secure),
                &token,
                PROXY_SESSION_EXPIRY_SECONDS,
                secure,
            ),
        ),
        clear_cookie(state_cookie, secure),
    ))
}

// MARK: Start
#[derive(Default, Deserialize)]
struct StartParams {
    host: Option<String>,
    path: Option<String>,
    state: Option<String>,
}

pub(crate) fn forward_auth_start(req: &Request, ctx: &Context) -> Result<Response> {
    let params = req
        .url
        .query()
        .and_then(|query| serde_urlencoded::from_str::<StartParams>(query).ok())
        .unwrap_or_default();
    let Some(app) = params
        .host
        .as_deref()
        .map(|host| find_forward_auth_app(ctx, host))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::BadRequest)
            .header("Content-Type", "text/plain")
            .body("Unknown app"));
    };
    let host = app.host.clone().unwrap_or_default();
    let path = safe_path(params.path.as_deref());
    let scheme = if ctx.is_secure() { "https" } else { "http" };

    // Without the state of the host the login can't be tied to the browser, so start over there
    let Some(state) = params
        .state
        .filter(|state| !state.is_empty() && state.len() <= 64)
    else {
        return Ok(redirect(format!("{scheme}://{host}{path}")));
    };

    let Some((session, user)) = lookup_session(req, ctx)? else {
        let next = format!(
            "/forward-auth/start?{}",
            serde_urlencoded::to_string([
                ("host", host.as_str()),
                ("path", path.as_str()),
                ("state", state.as_str())
            ])?
        );
        return Ok(redirect(format!(
            "/login?{}",
            serde_urlencoded::to_string([("next", next)])?
        )));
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
        return Ok(redirect(format!(
            "/denied?{}",
            serde_urlencoded::to_string([("app", app.name.as_str())])?
        )));
    }

    let code = random_token();
    let now = Timestamp::now();
    insert_auth_code(
        ctx,
        &AuthCode {
            id: Uuid::now_v7(),
            code_hash: hash_token(&code),
            app_id: app.id,
            user_id: user.id,
            session_id: session.id,
            redirect_uri: path,
            scope: String::new(),
            // Forward auth codes keep the hash of the state cookie of the host
            nonce: Some(hash_token(&state)),
            code_challenge: None,
            auth_time: session.created_at,
            mfa: session.mfa,
            expires_at: now + Duration::from_secs(AUTH_CODE_EXPIRY_SECONDS),
            used_at: None,
            created_at: now,
        },
    )?;
    log_event(
        &ctx.database,
        EventKind::AppAuthorized,
        Some(user.id),
        Some(app.id),
        &ip_address,
        None,
    )?;
    Ok(redirect(format!(
        "{scheme}://{host}{PROXY_CALLBACK_PATH}?{}",
        serde_urlencoded::to_string([("code", code)])?
    )))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    use super::*;
    use crate::router;
    use crate::test_utils::*;

    fn test_context() -> Context {
        let mut ctx = Context::with_test_database().unwrap();
        ctx.trusted_proxies = Arc::from([Ipv4Addr::LOCALHOST.into()]);
        ctx
    }

    fn traefik(router: &Router<Context>, uri: &str, cookie: Option<&str>) -> Response {
        let mut req = Request::get("http://localhost/forward-auth/traefik")
            .header("X-Forwarded-Host", "radarr.example.com")
            .header("X-Forwarded-Proto", "https")
            .header("X-Forwarded-Method", "GET")
            .header("X-Forwarded-Uri", uri);
        if let Some(cookie) = cookie {
            req = req.header("Cookie", cookie);
        }
        router.handle(&req)
    }

    /// The value of the cookie a response sets
    fn set_cookie_value(res: &Response, name: &str) -> String {
        res.headers
            .get_all("Set-Cookie")
            .find_map(|cookie| cookie.strip_prefix(&format!("{name}=")))
            .and_then(|cookie| cookie.split(';').next())
            .expect("cookie")
            .to_string()
    }

    #[test]
    fn test_safe_path() {
        assert_eq!(safe_path(Some("/movies?a=b")), "/movies?a=b");
        assert_eq!(safe_path(Some("//evil.example.com")), "/");
        assert_eq!(safe_path(Some("/\\evil.example.com")), "/");
        assert_eq!(safe_path(Some("https://evil.example.com")), "/");
        assert_eq!(safe_path(Some("/.plaatauth/callback?code=x")), "/");
        assert_eq!(safe_path(None), "/");
    }

    #[test]
    fn test_host_without_port() {
        assert_eq!(
            host_without_port("radarr.example.com"),
            "radarr.example.com"
        );
        assert_eq!(
            host_without_port("radarr.example.com:443"),
            "radarr.example.com"
        );
        assert_eq!(host_without_port("[2001:db8::1]"), "[2001:db8::1]");
        assert_eq!(host_without_port("[2001:db8::1]:443"), "[2001:db8::1]");
    }

    #[test]
    fn test_ipv4_mapped_trusted_proxy() {
        // A dual stack listener sees the IPv4 proxy as an IPv4-mapped IPv6 address
        let ctx = test_context();
        insert_test_forward_auth_app(&ctx, "radarr", "radarr.example.com");
        let mut req = Request::get("http://localhost/forward-auth/traefik")
            .header("X-Forwarded-Host", "radarr.example.com")
            .header("X-Forwarded-Uri", "/");
        req.client_addr = "[::ffff:127.0.0.1]:1234".parse().unwrap();
        assert_ne!(router(ctx).handle(&req).status, Status::Forbidden);
    }

    #[test]
    fn test_untrusted_peer_and_unknown_host() {
        let ctx = Context::with_test_database().unwrap();
        insert_test_forward_auth_app(&ctx, "radarr", "radarr.example.com");
        assert_eq!(traefik(&router(ctx), "/", None).status, Status::Forbidden);

        let ctx = test_context();
        let res = router(ctx).handle(
            &Request::get("http://localhost/forward-auth/traefik")
                .header("X-Forwarded-Host", "unknown.example.com"),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_full_forward_auth_flow() {
        let ctx = test_context();
        let router = router(ctx.clone());
        let app = insert_test_forward_auth_app(&ctx, "radarr", "radarr.example.com");
        let (user, token) = create_test_user_with_session(&ctx);
        bind_app_to_user(&ctx, app.id, user.id);

        // Not logged in on the host: off to the start page with a state cookie for this browser
        let res = traefik(&router, "/movies?page=2", None);
        assert_eq!(res.status, Status::Found);
        let state = set_cookie_value(&res, "__Host-plaatauth_state");
        let state_cookie = format!("__Host-plaatauth_state={state}");
        let start = res.headers.get("Location").unwrap().to_string();
        assert_eq!(
            start,
            format!(
                "http://localhost/forward-auth/start?host=radarr.example.com&path=%2Fmovies%3Fpage%3D2&state={state}"
            )
        );

        // POST requests can't follow the redirect
        let res = router.handle(
            &Request::get("http://localhost/forward-auth/traefik")
                .header("X-Forwarded-Host", "radarr.example.com")
                .header("X-Forwarded-Method", "POST"),
        );
        assert_eq!(res.status, Status::Unauthorized);

        // The start page hands out a code for the host
        let callback = |start: &str| {
            let res = router.handle(&Request::get(start).header("Cookie", session_cookie(&token)));
            let callback = res.headers.get("Location").unwrap().to_string();
            assert!(callback.starts_with("http://radarr.example.com/.plaatauth/callback?code="));
            callback
                .trim_start_matches("http://radarr.example.com")
                .to_string()
        };

        // A code only works in the browser that started the login
        let other_browser = callback(&start);
        assert_eq!(
            traefik(&router, &other_browser, None).status,
            Status::BadRequest
        );
        assert_eq!(
            traefik(
                &router,
                &other_browser,
                Some("__Host-plaatauth_state=other")
            )
            .status,
            Status::BadRequest
        );

        // The callback sets the host cookie and returns to the page
        let callback_uri = callback(&start);
        let res = traefik(&router, &callback_uri, Some(&state_cookie));
        assert_eq!(
            res.headers.get("Location"),
            Some("https://radarr.example.com/movies?page=2")
        );
        let proxy_token = set_cookie_value(&res, "__Host-plaatauth_proxy");
        assert!(res.headers.get_all("Set-Cookie").any(|cookie| {
            cookie.starts_with("__Host-plaatauth_proxy=") && cookie.contains("Secure")
        }));
        let proxy_token = format!("__Host-plaatauth_proxy={proxy_token}");

        // The code works once
        assert_eq!(
            traefik(&router, &callback_uri, Some(&state_cookie)).status,
            Status::BadRequest
        );

        let res = traefik(&router, "/movies", Some(&proxy_token));
        assert_eq!(res.status, Status::Ok);
        assert_eq!(
            res.headers.get("X-PlaatAuth-Username"),
            Some(user.username.as_str())
        );

        // Losing access ends access right away, a group binding gives it back
        ctx.database
            .execute("DELETE FROM app_bindings WHERE app_id = ?", app.id)
            .unwrap();
        assert_eq!(
            traefik(&router, "/movies", Some(&proxy_token)).status,
            Status::Found
        );
        let group = insert_test_group(&ctx, "admins", &[user.id]);
        bind_app_to_group(&ctx, app.id, group);
        assert_eq!(
            traefik(&router, "/movies", Some(&proxy_token)).status,
            Status::Ok
        );

        // Logging out of PlaatAuth ends the forward auth session
        ctx.database
            .execute("DELETE FROM sessions WHERE user_id = ?", user.id)
            .unwrap();
        assert_eq!(
            traefik(&router, "/movies", Some(&proxy_token)).status,
            Status::Found
        );
    }

    #[test]
    fn test_start_without_session_and_denied() {
        let ctx = test_context();
        let router = router(ctx.clone());
        let app = insert_test_forward_auth_app(&ctx, "radarr", "radarr.example.com");
        let res = router.handle(&Request::get("http://localhost/forward-auth/start?host=radarr.example.com&path=%2F%2Fevil.example.com&state=s1"));
        assert_eq!(
            res.headers.get("Location"),
            Some(
                "/login?next=%2Fforward-auth%2Fstart%3Fhost%3Dradarr.example.com%26path%3D%252F%26state%3Ds1"
            )
        );

        // Without a state the login starts over on the host, which sets one
        let res = router.handle(&Request::get(
            "http://localhost/forward-auth/start?host=radarr.example.com&path=%2Fmovies",
        ));
        assert_eq!(
            res.headers.get("Location"),
            Some("http://radarr.example.com/movies")
        );

        let group = insert_test_group(&ctx, "admins", &[]);
        bind_app_to_group(&ctx, app.id, group);
        let (_, token) = create_test_user_with_session(&ctx);
        let res = router.handle(
            &Request::get("http://localhost/forward-auth/start?host=radarr.example.com&state=s1")
                .header("Cookie", session_cookie(&token)),
        );
        assert!(
            res.headers
                .get("Location")
                .unwrap()
                .starts_with("/denied?app=")
        );
    }
}

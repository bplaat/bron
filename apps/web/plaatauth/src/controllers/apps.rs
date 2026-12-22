/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use base64::prelude::*;
use bsql::Connection;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::consts::MAX_ICON_SIZE;
use crate::context::Context;
use crate::controllers::{
    all_exist, client_ip, field_error, parse_body, parse_body_ctx, parse_path_id, require_auth,
};
use crate::crypto::{hash_token, random_token};
use crate::models::app::{app_to_api, find_app};
use crate::models::event::log_event;
use crate::models::{App, AppKind, EventKind, SubjectMode};

// MARK: Launcher
pub(crate) fn apps_index(_: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = require_auth!(ctx);
    let apps = ctx
        .database
        .query::<App>(
            format!(
                "SELECT {} FROM apps WHERE launch_url IS NOT NULL AND EXISTS (
                    SELECT 1 FROM app_bindings WHERE app_id = apps.id AND (user_id = ?1
                        OR group_id IN (SELECT group_id FROM group_users WHERE user_id = ?1)))
                ORDER BY COALESCE(category, '') ASC, name ASC",
                App::columns()
            ),
            user.id,
        )?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|app| -> Result<api::LauncherApp> {
            Ok(api::LauncherApp {
                has_icon: has_icon(&ctx.database, app.id)?,
                id: app.id,
                name: app.name,
                launch_url: app.launch_url,
                category: app.category,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Response::with_json(apps))
}

// MARK: Connected apps
/// The apps the user is signed in to: OIDC apps with live tokens and forward auth apps with a
/// live session on their host
pub(crate) fn account_apps_index(_: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = require_auth!(ctx);
    let apps = ctx
        .database
        .query::<(Uuid, String, AppKind, bool, Option<String>, Timestamp, Timestamp)>(
            "SELECT apps.id, apps.name, apps.kind, apps.icon IS NOT NULL,
                (SELECT scope FROM tokens WHERE user_id = ?1 AND app_id = apps.id AND expires_at > ?2
                    ORDER BY created_at DESC LIMIT 1),
                used.first_used_at, used.last_used_at
            FROM apps JOIN (
                SELECT app_id, MIN(created_at) AS first_used_at, MAX(created_at) AS last_used_at FROM (
                    SELECT app_id, created_at FROM tokens WHERE user_id = ?1 AND expires_at > ?2
                    UNION ALL
                    SELECT app_id, created_at FROM proxy_sessions WHERE user_id = ?1 AND expires_at > ?2
                ) GROUP BY app_id
            ) AS used ON used.app_id = apps.id
            ORDER BY used.last_used_at DESC",
            (user.id, Timestamp::now()),
        )?
        .map(|row| {
            row.map(
                |(id, name, kind, has_icon, scope, first_used_at, last_used_at)| {
                    api::ConnectedApp {
                        id,
                        name,
                        kind: kind.into(),
                        has_icon,
                        scope,
                        first_used_at,
                        last_used_at,
                    }
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(apps))
}

/// Sign the user out of an app: its tokens and forward auth sessions stop working
pub(crate) fn account_apps_revoke(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = require_auth!(ctx);
    let Some(app) = parse_path_id(req, "app_id")
        .map(|id| find_app(&ctx.database, "id = ?", id))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    for table in ["auth_codes", "tokens", "proxy_sessions"] {
        ctx.database.execute(
            format!("DELETE FROM {table} WHERE user_id = ? AND app_id = ?"),
            (user.id, app.id),
        )?;
    }
    log_event(
        &ctx.database,
        EventKind::AppRevoked,
        Some(user.id),
        Some(app.id),
        &client_ip(req, ctx),
        None,
    )?;
    Ok(Response::with_status(Status::NoContent))
}

fn has_icon(db: &Connection, app_id: Uuid) -> Result<bool> {
    Ok(db.query_some::<bool>("SELECT icon IS NOT NULL FROM apps WHERE id = ?", app_id)?)
}

pub(crate) fn apps_icon(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(app_id) = parse_path_id(req, "app_id") else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let Some(Some(icon)) = ctx
        .database
        .query::<Option<Vec<u8>>>("SELECT icon FROM apps WHERE id = ?", app_id)?
        .next()
        .transpose()?
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let Some(mime) = icon_mime(&icon) else {
        return Ok(Response::with_status(Status::NotFound));
    };
    Ok(Response::with_header("Content-Type", mime)
        .header("Content-Security-Policy", "default-src 'none'")
        .header("Cache-Control", "private, max-age=3600")
        .body(icon))
}

/// The type of a PNG or JPEG image by its magic bytes, other formats like SVG are refused
fn icon_mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else {
        None
    }
}

// MARK: Admin
#[derive(Validate, FromStruct)]
#[validate(context(Context))]
#[from_struct(api::AppBody, only_from)]
struct AppBody {
    #[validate(
        length(min = 1, max = 64),
        custom(validators::is_slug),
        custom(validators::is_unique_slug)
    )]
    slug: String,
    #[validate(length(min = 1, max = 128))]
    name: String,
    kind: api::AppKind,
    #[validate(length(max = 2048), url)]
    launch_url: Option<String>,
    #[validate(length(min = 1, max = 64))]
    category: Option<String>,
    public_client: bool,
    #[validate(custom(validators::are_redirect_uris))]
    redirect_uris: Vec<String>,
    subject_mode: api::SubjectMode,
    #[validate(
        length(min = 1, max = 253),
        custom(validators::is_host),
        custom(validators::is_unique_host)
    )]
    host: Option<String>,
    group_ids: Vec<Uuid>,
    user_ids: Vec<Uuid>,
}

mod validators {
    use super::*;

    fn is_unique(column: &str, value: &str, context: &Context) -> validate::Result {
        let count = context
            .database
            .query_some::<i64>(
                format!("SELECT COUNT(id) FROM apps WHERE {column} = ? AND id != ?"),
                (
                    value.to_string(),
                    context.update_target_id.unwrap_or_else(Uuid::nil),
                ),
            )
            .expect("Database error");
        if count != 0 {
            return Err(validate::Error::new(format!("{column} is already taken")));
        }
        Ok(())
    }

    pub(super) fn is_unique_slug(value: &str, context: &Context) -> validate::Result {
        is_unique("slug", value, context)
    }

    pub(super) fn is_unique_host(value: &str, context: &Context) -> validate::Result {
        is_unique("host", value, context)
    }

    pub(super) fn is_slug(value: &str, _: &Context) -> validate::Result {
        if value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            Ok(())
        } else {
            Err(validate::Error::new(
                "Can only contain lowercase letters, digits and -",
            ))
        }
    }

    pub(super) fn is_host(value: &str, _: &Context) -> validate::Result {
        let valid = value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        });
        if valid {
            Ok(())
        } else {
            Err(validate::Error::new(
                "Must be a lowercase host name like app.example.com",
            ))
        }
    }

    /// Absolute redirect URIs without fragment, custom schemes are allowed for native apps
    pub(super) fn are_redirect_uris(value: &[String], _: &Context) -> validate::Result {
        if value.len() > 16 {
            return Err(validate::Error::new("At most 16 redirect URIs"));
        }
        for uri in value {
            let valid = uri.len() <= 2048 && !uri.contains('#') && is_redirect_uri(uri);
            if !valid {
                return Err(validate::Error::new(format!("Invalid redirect URI: {uri}")));
            }
        }
        Ok(())
    }
}

/// An http(s) URL with host, or a native app URI with its own scheme like `app.immich:///callback`
fn is_redirect_uri(uri: &str) -> bool {
    let Some((scheme, rest)) = uri.split_once(':') else {
        return false;
    };
    match scheme {
        "http" | "https" => {
            url::Url::parse(uri).is_ok_and(|url| url.host().is_some_and(|host| !host.is_empty()))
        }
        "javascript" | "data" | "file" | "vbscript" | "blob" => false,
        _ => {
            scheme.starts_with(|c: char| c.is_ascii_lowercase())
                && scheme.chars().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.')
                })
                && !rest.is_empty()
                && !uri.chars().any(|c| c.is_control() || c.is_whitespace())
        }
    }
}

pub(crate) fn admin_apps_index(_: &Request, ctx: &Context) -> Result<Response> {
    let apps = ctx
        .database
        .query::<App>(
            format!("SELECT {} FROM apps ORDER BY name ASC", App::columns()),
            (),
        )?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|app| app_to_api(ctx, app))
        .collect::<Result<Vec<_>>>()?;
    Ok(Response::with_json(apps))
}

/// Check the kind specific fields, returns an error response when they don't fit the kind
fn check_kind_fields(body: &AppBody) -> Option<Response> {
    match AppKind::from(body.kind) {
        AppKind::Oidc if body.redirect_uris.is_empty() => Some(field_error(
            "redirect_uris",
            "An OIDC app needs a redirect URI",
        )),
        AppKind::Oidc if body.host.is_some() => {
            Some(field_error("host", "Only for forward auth apps"))
        }
        AppKind::ForwardAuth if body.host.is_none() => {
            Some(field_error("host", "A forward auth app needs a host"))
        }
        AppKind::ForwardAuth if !body.redirect_uris.is_empty() => {
            Some(field_error("redirect_uris", "Only for OIDC apps"))
        }
        _ => None,
    }
}

/// Apply the body to the app, returns a new client secret when the app became a confidential
/// OIDC client
fn apply_body(app: &mut App, body: &AppBody) -> Option<String> {
    app.slug = body.slug.clone();
    app.name = body.name.clone();
    app.kind = AppKind::from(body.kind);
    app.launch_url = body.launch_url.clone();
    app.category = body.category.clone();
    app.redirect_uris = body.redirect_uris.join("\n");
    app.subject_mode = SubjectMode::from(body.subject_mode);
    app.host = body.host.clone();
    app.updated_at = Timestamp::now();
    if app.kind == AppKind::ForwardAuth {
        app.client_id = None;
        app.client_secret_hash = None;
        return None;
    }
    if app.client_id.is_none() {
        app.client_id = Some(random_token());
    }
    if body.public_client {
        app.client_secret_hash = None;
        None
    } else if app.client_secret_hash.is_none() {
        let secret = new_client_secret();
        app.client_secret_hash = Some(hash_token(&secret));
        Some(secret)
    } else {
        None
    }
}

fn new_client_secret() -> String {
    format!("{}{}", random_token(), random_token())
}

/// Store an app and replace its bindings in one transaction
fn save_app(db: &Connection, app: &App, body: &AppBody, insert: bool) -> Result<()> {
    db.transaction(|db| -> Result<()> {
        if insert {
            db.execute(
                format!("INSERT INTO apps ({}) VALUES ({})", App::columns(), App::values()),
                app.clone(),
            )?;
        } else {
            db.execute(
                "UPDATE apps SET slug = ?, name = ?, kind = ?, launch_url = ?, category = ?, client_id = ?, client_secret_hash = ?, redirect_uris = ?, subject_mode = ?, host = ?, updated_at = ? WHERE id = ?",
                (
                    app.slug.clone(),
                    app.name.clone(),
                    app.kind,
                    app.launch_url.clone(),
                    app.category.clone(),
                    app.client_id.clone(),
                    app.client_secret_hash.clone(),
                    app.redirect_uris.clone(),
                    app.subject_mode,
                    app.host.clone(),
                    app.updated_at,
                    app.id,
                ),
            )?;
        }
        db.execute("DELETE FROM app_bindings WHERE app_id = ?", app.id)?;
        for group_id in &body.group_ids {
            db.execute(
                "INSERT OR IGNORE INTO app_bindings (app_id, group_id) VALUES (?, ?)",
                (app.id, *group_id),
            )?;
        }
        for user_id in &body.user_ids {
            db.execute(
                "INSERT OR IGNORE INTO app_bindings (app_id, user_id) VALUES (?, ?)",
                (app.id, *user_id),
            )?;
        }
        Ok(())
    })
}

fn bindings_exist(ctx: &Context, body: &AppBody) -> Result<bool> {
    Ok(all_exist(&ctx.database, "groups", &body.group_ids)?
        && all_exist(&ctx.database, "users", &body.user_ids)?)
}

pub(crate) fn admin_apps_create(req: &Request, ctx: &Context) -> Result<Response> {
    let body = parse_body_ctx!(req, api::AppBody, AppBody, ctx);
    if let Some(res) = check_kind_fields(&body) {
        return Ok(res);
    }
    if !bindings_exist(ctx, &body)? {
        return Ok(Response::with_status(Status::NotFound));
    }
    let mut app = App::default();
    let client_secret = apply_body(&mut app, &body);
    save_app(&ctx.database, &app, &body, true)?;
    Ok(Response::with_json(api::AppSecretResponse {
        app: app_to_api(ctx, app)?,
        client_secret,
    }))
}

fn get_app(req: &Request, ctx: &Context) -> Result<Option<App>> {
    match parse_path_id(req, "app_id") {
        Some(app_id) => find_app(&ctx.database, "id = ?", app_id),
        None => Ok(None),
    }
}

pub(crate) fn admin_apps_update(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(mut app) = get_app(req, ctx)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let mut validate_ctx = ctx.clone();
    validate_ctx.update_target_id = Some(app.id);
    let body = parse_body_ctx!(req, api::AppBody, AppBody, &validate_ctx);
    if let Some(res) = check_kind_fields(&body) {
        return Ok(res);
    }
    if !bindings_exist(ctx, &body)? {
        return Ok(Response::with_status(Status::NotFound));
    }
    let client_secret = apply_body(&mut app, &body);
    save_app(&ctx.database, &app, &body, false)?;
    Ok(Response::with_json(api::AppSecretResponse {
        app: app_to_api(ctx, app)?,
        client_secret,
    }))
}

pub(crate) fn admin_apps_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(app) = get_app(req, ctx)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    ctx.database
        .execute("DELETE FROM apps WHERE id = ?", app.id)?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn admin_apps_secret(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(app) = get_app(req, ctx)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    if app.kind != AppKind::Oidc || app.is_public_client() {
        return Ok(Response::with_status(Status::BadRequest));
    }
    let secret = new_client_secret();
    ctx.database.transaction(|db| -> Result<()> {
        db.execute(
            "UPDATE apps SET client_secret_hash = ?, updated_at = ? WHERE id = ?",
            (hash_token(&secret), Timestamp::now(), app.id),
        )?;
        // A leaked secret must not keep working through its tokens
        db.execute("DELETE FROM tokens WHERE app_id = ?", app.id)?;
        Ok(())
    })?;
    Ok(Response::with_json(api::AppSecretResponse {
        app: app_to_api(ctx, app)?,
        client_secret: Some(secret),
    }))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::AppIconBody, only_from)]
struct AppIconBody {
    #[validate(length(max = 400_000))]
    icon: Option<String>,
}

pub(crate) fn admin_apps_icon(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(app) = get_app(req, ctx)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let body = parse_body!(req, api::AppIconBody, AppIconBody);
    let icon = match body.icon.as_deref().map(decode_icon_data_url) {
        None => None,
        Some(Some(icon)) => Some(icon),
        Some(None) => {
            return Ok(field_error(
                "icon",
                "Must be a PNG or JPEG data URL of at most 256 KiB",
            ));
        }
    };
    ctx.database.execute(
        "UPDATE apps SET icon = ?, updated_at = ? WHERE id = ?",
        (icon, Timestamp::now(), app.id),
    )?;
    Ok(Response::with_json(app_to_api(ctx, app)?))
}

/// Decode a PNG or JPEG data URL, the content must match its type
fn decode_icon_data_url(data_url: &str) -> Option<Vec<u8>> {
    let (header, data) = data_url.strip_prefix("data:")?.split_once(',')?;
    let mime = header.strip_suffix(";base64")?;
    let icon = BASE64_STANDARD.decode(data).ok()?;
    (icon.len() <= MAX_ICON_SIZE && icon_mime(&icon) == Some(mime)).then_some(icon)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::*;

    fn oidc_body(slug: &str) -> serde_json::Value {
        serde_json::json!({
            "slug": slug,
            "name": "Notes",
            "kind": "oidc",
            "launchUrl": "https://notes.example.com",
            "category": "Other",
            "publicClient": false,
            "redirectUris": ["https://notes.example.com/auth/callback"],
            "subjectMode": "user_id",
            "groupIds": [],
            "userIds": []
        })
    }

    #[test]
    fn test_create_app_with_secret_and_regenerate() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_admin_with_session(&ctx);

        let res = router.handle(&api_request(
            "POST",
            "/api/admin/apps",
            &token,
            oidc_body("notes"),
        ));
        assert_eq!(res.status, Status::Ok);
        let created = serde_json::from_slice::<api::AppSecretResponse>(&res.body).unwrap();
        let secret = created.client_secret.unwrap();
        assert!(!created.app.public_client);
        // Only the hash of the secret is stored
        let stored = ctx
            .database
            .query_some::<String>(
                "SELECT client_secret_hash FROM apps WHERE id = ?",
                created.app.id,
            )
            .unwrap();
        assert_eq!(stored, hash_token(&secret));

        let res = router.handle(&api_request(
            "POST",
            "/api/admin/apps",
            &token,
            oidc_body("notes"),
        ));
        assert_eq!(res.status, Status::BadRequest);

        // Updating keeps the secret
        let res = router.handle(&api_request(
            "PUT",
            &format!("/api/admin/apps/{}", created.app.id),
            &token,
            oidc_body("notes"),
        ));
        assert_eq!(res.status, Status::Ok);
        assert!(
            serde_json::from_slice::<api::AppSecretResponse>(&res.body)
                .unwrap()
                .client_secret
                .is_none()
        );

        let res = router.handle(&api_request(
            "POST",
            &format!("/api/admin/apps/{}/secret", created.app.id),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::Ok);
        let new_secret = serde_json::from_slice::<api::AppSecretResponse>(&res.body)
            .unwrap()
            .client_secret
            .unwrap();
        assert_ne!(new_secret, secret);
    }

    #[test]
    fn test_app_validation() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_admin_with_session(&ctx);
        let create = |body: serde_json::Value| {
            router
                .handle(&api_request("POST", "/api/admin/apps", &token, body))
                .status
        };

        let mut body = oidc_body("a");
        body["redirectUris"] = serde_json::json!(["javascript:alert(1)"]);
        assert_eq!(create(body), Status::BadRequest);
        let mut body = oidc_body("a");
        body["redirectUris"] = serde_json::json!(["https://a.example.com/cb#fragment"]);
        assert_eq!(create(body), Status::BadRequest);
        let mut body = oidc_body("a");
        body["redirectUris"] = serde_json::json!([]);
        assert_eq!(create(body), Status::BadRequest);
        let mut body = oidc_body("Bad Slug");
        body["slug"] = "Bad Slug".into();
        assert_eq!(create(body), Status::BadRequest);
        let mut body = oidc_body("a");
        body["groupIds"] = serde_json::json!([Uuid::now_v7()]);
        assert_eq!(create(body), Status::NotFound);

        // Native app redirect URIs with a custom scheme are allowed
        let mut body = oidc_body("immich");
        body["redirectUris"] = serde_json::json!(["app.immich:///oauth-callback"]);
        body["publicClient"] = true.into();
        assert_eq!(create(body), Status::Ok);

        let mut body = oidc_body("radarr");
        body["kind"] = "forward_auth".into();
        body["redirectUris"] = serde_json::json!([]);
        assert_eq!(create(body.clone()), Status::BadRequest);
        body["host"] = "radarr.example.com".into();
        assert_eq!(create(body), Status::Ok);
    }

    #[test]
    fn test_launcher_shows_only_accessible_apps() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        // Apps without bindings are closed
        insert_test_oidc_app(&ctx, "unbound", false);
        let restricted = insert_test_oidc_app(&ctx, "restricted", false);
        let group = insert_test_group(&ctx, "admins", &[]);
        bind_app_to_group(&ctx, restricted.id, group);

        let names = |router: &small_router::Router<Context>| {
            let res = router.handle(
                &Request::get("http://localhost/api/apps").header("Cookie", session_cookie(&token)),
            );
            serde_json::from_slice::<Vec<api::LauncherApp>>(&res.body)
                .unwrap()
                .into_iter()
                .map(|app| app.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&router), Vec::new());
        add_user_to_group(&ctx, group, user.id);
        assert_eq!(names(&router), vec![restricted.id]);
    }

    #[test]
    fn test_connected_apps_and_revoke() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (other, _) = create_test_user_with_session(&ctx);
        let app = insert_test_oidc_app(&ctx, "notes", false);
        let insert_token = |user_id: Uuid| {
            let now = Timestamp::now();
            ctx.database
                .execute(
                    "INSERT INTO tokens (id, token_hash, kind, grant_id, app_id, user_id, scope, auth_time, mfa, expires_at, created_at)
                        VALUES (?, ?, 0, ?, ?, ?, 'openid email', ?, 0, ?, ?)",
                    (
                        Uuid::now_v7(),
                        random_token(),
                        Uuid::now_v7(),
                        app.id,
                        user_id,
                        now,
                        now + std::time::Duration::from_secs(60),
                        now,
                    ),
                )
                .unwrap();
        };
        insert_token(user.id);
        insert_token(other.id);

        let res = router.handle(
            &Request::get("http://localhost/api/account/apps")
                .header("Cookie", session_cookie(&token)),
        );
        let apps = serde_json::from_slice::<Vec<api::ConnectedApp>>(&res.body).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, app.id);
        assert_eq!(apps[0].scope.as_deref(), Some("openid email"));

        // Signing out of the app only ends the access of this user
        let revoke = |id: Uuid| {
            router
                .handle(&api_request(
                    "DELETE",
                    &format!("/api/account/apps/{id}"),
                    &token,
                    serde_json::Value::Null,
                ))
                .status
        };
        assert_eq!(revoke(app.id), Status::NoContent);
        assert_eq!(revoke(Uuid::now_v7()), Status::NotFound);
        let tokens = |user_id: Uuid| {
            ctx.database
                .query_some::<i64>("SELECT COUNT(id) FROM tokens WHERE user_id = ?", user_id)
                .unwrap()
        };
        assert_eq!(tokens(user.id), 0);
        assert_eq!(tokens(other.id), 1);
    }

    #[test]
    fn test_icon_upload_only_png_or_jpeg() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_admin_with_session(&ctx);
        let app = insert_test_oidc_app(&ctx, "notes", false);
        let png = b"\x89PNG\r\n\x1a\nrest";
        let upload = |icon: &str| {
            router.handle(&api_request(
                "PUT",
                &format!("/api/admin/apps/{}/icon", app.id),
                &token,
                serde_json::json!({ "icon": icon }),
            ))
        };

        let svg = format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(b"<svg onload=alert(1)>")
        );
        assert_eq!(upload(&svg).status, Status::BadRequest);
        let res = upload(&format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(png)
        ));
        assert_eq!(res.status, Status::Ok);
        assert!(
            serde_json::from_slice::<api::App>(&res.body)
                .unwrap()
                .has_icon
        );

        let res = router.handle(
            &Request::get(format!("http://localhost/api/apps/{}/icon", app.id))
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.headers.get("Content-Type"), Some("image/png"));
        assert_eq!(res.body, png);
    }
}

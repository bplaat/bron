/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::process::ExitCode;

use rust_embed::Embed;
use small_web_framework::RouterBuilderExt;
use small_web_framework::prelude::*;

use crate::context::Context;
use crate::controllers::*;

#[allow(dead_code)]
mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod commands;
mod consts;
mod context;
mod controllers;
mod imports;
mod models;
mod push;
mod tasks;
#[cfg(test)]
mod test_utils;

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

/// The Content-Security-Policy of the web app, which registers a service worker and a push token
/// at Firebase for the push notifications of drops
const CSP: &str = concat!(
    "default-src 'self'; ",
    "script-src 'self'; ",
    "script-src-attr 'none'; ",
    "style-src 'self'; ",
    "style-src-attr 'none'; ",
    "img-src 'self' data: blob:; ",
    "connect-src 'self' https://firebaseinstallations.googleapis.com https://fcmregistrations.googleapis.com; ",
    "object-src 'none'; ",
    "frame-src 'none'; ",
    "frame-ancestors 'none'; ",
    "base-uri 'none'; ",
    "form-action 'self'; ",
    "worker-src 'self'",
);

pub(crate) fn router(ctx: Context) -> Router<Context> {
    let origin = ctx.auth.server_origin.clone();
    RouterBuilder::with(ctx)
        .log_requests()
        .cors(origin)
        .security_headers()
        .auth_optional()
        // Guest routes
        .get("/api", home)
        .get("/api/push/config", push_config)
        .guest_routes()
        .spa_with_csp::<WebAssets>(CSP)
        // Authed routes
        .auth_required()
        .user_routes()
        // Users
        .get("/api/users/:user_id/notes", users_notes)
        .post("/api/users/:user_id/notes", users_notes_create)
        .put("/api/users/:user_id/notes/reorder", users_notes_reorder)
        .get("/api/users/:user_id/notes/pinned", users_notes_pinned)
        .put(
            "/api/users/:user_id/notes/pinned/reorder",
            users_notes_pinned_reorder,
        )
        .get("/api/users/:user_id/notes/archived", users_notes_archived)
        .put(
            "/api/users/:user_id/notes/archived/reorder",
            users_notes_archived_reorder,
        )
        .get("/api/users/:user_id/notes/trashed", users_notes_trashed)
        .delete(
            "/api/users/:user_id/notes/trashed/clear",
            users_notes_trashed_clear,
        )
        // Devices
        .post("/api/users/:user_id/sync", users_sync)
        .get("/api/users/:user_id/devices", users_devices)
        .post("/api/users/:user_id/devices", users_devices_create)
        .put("/api/devices/:device_id", devices_update)
        .delete("/api/devices/:device_id", devices_delete)
        // Drops
        .get("/api/users/:user_id/drops", users_drops)
        .post("/api/users/:user_id/drops", users_drops_create)
        .post("/api/users/:user_id/drops/text", users_drops_create_text)
        .get("/api/users/:user_id/drops/sent", users_drops_sent)
        .get("/api/drops/:drop_id/file", drops_file)
        .delete("/api/drops/:drop_id", drops_delete)
        // Notes
        .get("/api/notes", notes_index)
        .post("/api/notes", notes_create)
        .get("/api/notes/:note_id", notes_show)
        .put("/api/notes/:note_id", notes_update)
        .delete("/api/notes/:note_id", notes_delete)
        // Imports
        .post("/api/imports/google-keep", imports_google_keep)
        .build()
}

fn main() -> ExitCode {
    small_web_framework::commands::cli("plaatnotes", env!("CARGO_PKG_VERSION"))
        .commands(commands::all())
        .run()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use small_http::{Request, Response, Status};
    use small_web_framework::auth::{User, password_hash};

    use super::*;

    fn post(router: &Router<Context>, path: &str, body: &str) -> Response {
        router.handle(
            &Request::post(format!("http://localhost/api/auth/{path}"))
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }

    // The accounts are tested in small-web-framework, this checks them with the database of the app
    #[test]
    fn test_login_and_password_reset() {
        let ctx = Context::with_test_database().unwrap();
        let forgot = r#"{"email":"test@example.com"}"#;
        ctx.auth
            .insert_user(User {
                email: "test@example.com".to_string(),
                password: password_hash("OldP@ssw0rd"),
                ..Default::default()
            })
            .unwrap();
        let router = router(ctx.clone());

        let res = post(&router, "forgot-password", forgot);
        assert_eq!(res.status, Status::NoContent);
        let mail = ctx.auth.mailer.sent().remove(0);
        let (_, link) = mail.body.split_once("/auth/reset-password#").unwrap();
        let token = link.split_whitespace().next().unwrap();
        let reset = format!(r#"{{"token":"{token}","password":"NewP@ssw0rd"}}"#);
        let res = post(&router, "reset-password", &reset);
        assert_eq!(res.status, Status::NoContent);

        let login = |password: &str| {
            let body = format!(r#"{{"email":"test@example.com","password":"{password}"}}"#);
            post(&router, "login", &body)
        };
        assert_eq!(login("OldP@ssw0rd").status, Status::Unauthorized);
        let res = login("NewP@ssw0rd");
        assert_eq!(res.status, Status::Ok);
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .token;
        let res =
            router.handle(&Request::get("http://localhost/api/auth/validate").bearer_auth(&token));
        assert_eq!(res.status, Status::Ok);
    }
}

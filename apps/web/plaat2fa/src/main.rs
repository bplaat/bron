/*
 * Copyright (c) 2026 Bastiaan van der Plaat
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
mod context;
mod controllers;
mod imports;
mod models;
#[cfg(test)]
mod test_utils;

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

pub(crate) fn router(ctx: Context) -> Router<Context> {
    let origin = ctx.auth.server_origin.clone();
    RouterBuilder::with(ctx)
        .log_requests()
        .cors(origin)
        .security_headers()
        .auth_optional()
        // Guest routes
        .get("/api", home)
        .guest_routes()
        .spa::<WebAssets>()
        // Authed routes
        .auth_required()
        .user_routes()
        // Users
        .get("/api/users/:user_id/accounts", users_accounts)
        .post("/api/users/:user_id/accounts", users_accounts_create)
        .post("/api/users/:user_id/accounts/batch", users_accounts_batch)
        .put(
            "/api/users/:user_id/accounts/reorder",
            users_accounts_reorder,
        )
        .get("/api/users/:user_id/groups", users_groups)
        .post("/api/users/:user_id/groups", users_groups_create)
        .put("/api/users/:user_id/groups/reorder", users_groups_reorder)
        .post("/api/users/:user_id/sync", users_sync)
        .get("/api/users/:user_id/exports/2fauth", users_exports_2fauth)
        .get("/api/users/:user_id/exports/otpauth", users_exports_otpauth)
        // Accounts
        .get("/api/accounts/:account_id", accounts_show)
        .put("/api/accounts/:account_id", accounts_update)
        .delete("/api/accounts/:account_id", accounts_delete)
        .post("/api/accounts/:account_id/otp", accounts_otp)
        // Groups
        .get("/api/groups/:group_id", groups_show)
        .put("/api/groups/:group_id", groups_update)
        .delete("/api/groups/:group_id", groups_delete)
        // Imports
        .post("/api/imports/parse", imports_parse)
        .build()
}

fn main() -> ExitCode {
    small_web_framework::commands::cli("plaat2fa", env!("CARGO_PKG_VERSION"))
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
        let mut ctx = Context::with_test_database().unwrap();
        let forgot = r#"{"email":"test@example.com"}"#;

        // Off by default, as it gives whoever reads the mail of a user all their codes
        let res = post(&router(ctx.clone()), "forgot-password", forgot);
        assert_eq!(res.status, Status::Forbidden);
        ctx.auth.options.password_reset = true;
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

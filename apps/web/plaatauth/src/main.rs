/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::process::ExitCode;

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
mod cookies;
mod crypto;
mod import;
mod keys;
mod layers;
mod mfa;
mod models;
mod rate_limit;
mod tasks;
#[cfg(test)]
mod test_utils;

pub(crate) fn router(ctx: Context) -> Router<Context> {
    // OIDC and forward auth routes, they check their own session cookies
    let router = RouterBuilder::<Context>::with(ctx)
        .log_requests()
        .security_headers()
        .post_layer(layers::security_headers_post_layer)
        .pre_layer(layers::cors_pre_layer)
        .post_layer(layers::cors_post_layer)
        .get("/.well-known/openid-configuration", oidc_discovery)
        .get("/oauth/jwks", oidc_jwks)
        .get("/oauth/authorize", oidc_authorize)
        .post("/oauth/authorize", oidc_authorize)
        .post("/oauth/token", oidc_token)
        .get("/oauth/userinfo", oidc_userinfo)
        .post("/oauth/userinfo", oidc_userinfo)
        .post("/oauth/revoke", oidc_revoke)
        .get("/oauth/logout", oidc_end_session)
        .post("/oauth/logout", oidc_end_session)
        .any("/forward-auth/traefik", forward_auth_traefik)
        .get("/forward-auth/start", forward_auth_start);

    // Guest routes
    let router = router
        .csrf(layers::CSRF_HEADER.0, layers::CSRF_HEADER.1)
        .pre_layer(layers::auth_optional_pre_layer)
        .get("/api", home)
        .get("/api/auth/config", auth_config)
        .post("/api/auth/login", auth_login)
        .post("/api/auth/login/mfa", auth_login_mfa)
        .post("/api/auth/verify-email", auth_verify_email)
        .post("/api/auth/forgot-password", auth_forgot_password)
        .post("/api/auth/reset-password", auth_reset_password)
        .spa::<layers::WebAssets>();

    // Authed routes
    let router = router
        .pre_layer(layers::auth_required_pre_layer)
        .get("/api/auth/session", auth_session)
        .post("/api/auth/logout", auth_logout)
        .put("/api/account", account_update)
        .post("/api/account/change-password", account_change_password)
        .post("/api/account/mfa/setup", account_mfa_setup)
        .post("/api/account/mfa/enable", account_mfa_enable)
        .post("/api/account/mfa/disable", account_mfa_disable)
        .post(
            "/api/account/mfa/recovery-codes",
            account_mfa_recovery_codes,
        )
        .post("/api/account/verify-email", account_verify_email)
        .get("/api/account/apps", account_apps_index)
        .delete("/api/account/apps/:app_id", account_apps_revoke)
        .get("/api/account/sessions", account_sessions)
        .delete("/api/account/sessions/:session_id", account_sessions_delete)
        .get("/api/apps", apps_index)
        .get("/api/apps/:app_id/icon", apps_icon);

    // Admin routes
    router
        .pre_layer(layers::admin_required_pre_layer)
        .get("/api/admin/users", admin_users_index)
        .post("/api/admin/users", admin_users_create)
        .put("/api/admin/users/:user_id", admin_users_update)
        .delete("/api/admin/users/:user_id", admin_users_delete)
        .delete("/api/admin/users/:user_id/mfa", admin_users_mfa_delete)
        .get("/api/admin/groups", admin_groups_index)
        .post("/api/admin/groups", admin_groups_create)
        .put("/api/admin/groups/:group_id", admin_groups_update)
        .delete("/api/admin/groups/:group_id", admin_groups_delete)
        .get("/api/admin/apps", admin_apps_index)
        .post("/api/admin/apps", admin_apps_create)
        .put("/api/admin/apps/:app_id", admin_apps_update)
        .delete("/api/admin/apps/:app_id", admin_apps_delete)
        .post("/api/admin/apps/:app_id/secret", admin_apps_secret)
        .put("/api/admin/apps/:app_id/icon", admin_apps_icon)
        .get("/api/admin/events", admin_events_index)
        .build()
}

fn main() -> ExitCode {
    small_web_framework::commands::cli("plaatauth", env!("CARGO_PKG_VERSION"))
        .commands(commands::all())
        .run()
}

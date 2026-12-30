/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::{Request, Response};
use small_router::RouterBuilder;

use crate::auth::controllers::auth::{
    auth_config, auth_login, auth_logout, auth_oidc_app_login, auth_oidc_authorize,
    auth_oidc_callback, auth_validate,
};
use crate::auth::controllers::password_reset::{auth_forgot_password, auth_reset_password};
use crate::auth::controllers::sessions::{
    sessions_delete, sessions_index, sessions_show, users_sessions,
};
use crate::auth::controllers::users::{
    users_change_password, users_create, users_delete, users_index, users_login, users_show,
    users_update,
};
use crate::auth::{Auth, HasAuth};

pub(crate) mod auth;
pub(crate) mod password_reset;
pub(crate) mod sessions;
pub(crate) mod users;

// MARK: Routes
/// Run a handler with the accounts of the request context
fn with_auth<C: HasAuth>(
    handler: fn(&Request, &Auth) -> Result<Response>,
) -> impl Fn(&Request, &C) -> Result<Response> + Send + Sync + 'static {
    move |req, ctx| handler(req, ctx.auth())
}

/// Add the routes to log in and reset a password, which need no user
pub fn guest_routes<C: HasAuth>(router: RouterBuilder<C>) -> RouterBuilder<C> {
    router
        .get("/api/auth/config", with_auth(auth_config))
        .post("/api/auth/login", with_auth(auth_login))
        .post("/api/auth/forgot-password", with_auth(auth_forgot_password))
        .post("/api/auth/reset-password", with_auth(auth_reset_password))
        .get("/api/auth/oidc/authorize", with_auth(auth_oidc_authorize))
        .post("/api/auth/oidc/callback", with_auth(auth_oidc_callback))
        .post("/api/auth/oidc/app-login", with_auth(auth_oidc_app_login))
}

/// Add the routes of users and sessions, use them behind [`crate::auth::auth_required_pre_layer`]
pub fn user_routes<C: HasAuth>(router: RouterBuilder<C>) -> RouterBuilder<C> {
    router
        .get("/api/auth/validate", with_auth(auth_validate))
        .post("/api/auth/logout", with_auth(auth_logout))
        .get("/api/users", with_auth(users_index))
        .post("/api/users", with_auth(users_create))
        .get("/api/users/:user_id", with_auth(users_show))
        .put("/api/users/:user_id", with_auth(users_update))
        .delete("/api/users/:user_id", with_auth(users_delete))
        .post(
            "/api/users/:user_id/change-password",
            with_auth(users_change_password),
        )
        .post("/api/users/:user_id/login", with_auth(users_login))
        .get("/api/users/:user_id/sessions", with_auth(users_sessions))
        .get("/api/sessions", with_auth(sessions_index))
        .get("/api/sessions/:session_id", with_auth(sessions_show))
        .delete("/api/sessions/:session_id", with_auth(sessions_delete))
}

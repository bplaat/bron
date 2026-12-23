/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::{Request, Response, Status};
use small_router::RouterBuilder;

use crate::controllers::auth::{
    auth_config, auth_login, auth_logout, auth_oidc_app_login, auth_oidc_authorize,
    auth_oidc_callback, auth_validate,
};
use crate::controllers::password_reset::{auth_forgot_password, auth_reset_password};
use crate::controllers::sessions::{
    sessions_delete, sessions_index, sessions_show, users_sessions,
};
use crate::controllers::users::{
    users_change_password, users_create, users_delete, users_index, users_login, users_show,
    users_update,
};
use crate::{Auth, HasAuth, api};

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

/// Add the routes of users and sessions, use them behind [`crate::auth_required_pre_layer`]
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

// MARK: Responses
pub(crate) fn not_found(_: &Request, _: &Auth) -> Result<Response> {
    Ok(Response::with_status(Status::NotFound))
}

pub(crate) fn bad_request(report: validate::Report) -> Response {
    Response::with_status(Status::BadRequest).json(api::Report::from(report))
}

/// A validation report with one error
pub(crate) fn field_error(field: &str, code: &str) -> Response {
    let mut report = validate::Report::new();
    report.insert_error(field, code);
    bad_request(report)
}

// MARK: Macros

/// Unwrap the authenticated user from context. All callers must be behind `auth_required_pre_layer`.
macro_rules! require_auth {
    ($ctx:expr) => {
        match $ctx.user.as_ref() {
            Some(u) => u,
            None => return Ok(Response::with_status(Status::Unauthorized)),
        }
    };
}

/// Parse and validate the index query parameters from the request URL.
macro_rules! parse_index_query {
    ($req:expr) => {{
        use validate::Validate as _;
        let query = match $req.url.query() {
            Some(q) => match serde_urlencoded::from_str::<crate::models::IndexQuery>(q) {
                Ok(q) => q,
                Err(_) => {
                    return Ok(small_http::Response::with_status(
                        small_http::Status::BadRequest,
                    ));
                }
            },
            None => crate::models::IndexQuery::default(),
        };
        if let Err(report) = query.validate() {
            return Ok(crate::controllers::bad_request(report));
        }
        query
    }};
}

/// Parse and validate a JSON body. `$api_type` is the API struct, `$internal_type` the validated internal struct.
macro_rules! parse_body {
    ($req:expr, $api_type:ty, $internal_type:ty) => {{
        use validate::Validate as _;
        let body = match $req.parse_body::<$api_type>() {
            Ok(b) => Into::<$internal_type>::into(b),
            Err(e) => {
                return Ok(small_http::Response::with_status(small_http::Status::from(
                    e,
                )));
            }
        };
        if let Err(report) = body.validate() {
            return Ok(crate::controllers::bad_request(report));
        }
        body
    }};
}

/// Parse and validate a JSON body where the validator needs the request context.
macro_rules! parse_body_ctx {
    ($req:expr, $api_type:ty, $internal_type:ty, $ctx:expr) => {{
        use validate::Validate as _;
        let body = match $req.parse_body::<$api_type>() {
            Ok(b) => Into::<$internal_type>::into(b),
            Err(e) => {
                return Ok(small_http::Response::with_status(small_http::Status::from(
                    e,
                )));
            }
        };
        if let Err(report) = body.validate_with($ctx) {
            return Ok(crate::controllers::bad_request(report));
        }
        body
    }};
}

pub(crate) use parse_body;
pub(crate) use parse_body_ctx;
pub(crate) use parse_index_query;
pub(crate) use require_auth;

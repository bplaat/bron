/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::{Request, Response, Status};

use crate::Context;
pub(crate) use crate::controllers::auth::{
    auth_config, auth_login, auth_logout, auth_oidc_authorize, auth_oidc_callback, auth_validate,
};
pub(crate) use crate::controllers::imports::imports_google_keep;
pub(crate) use crate::controllers::notes::{
    notes_create, notes_delete, notes_index, notes_show, notes_update,
};
pub(crate) use crate::controllers::sessions::{
    sessions_delete, sessions_index, sessions_show, users_sessions,
};
pub(crate) use crate::controllers::users::{
    users_change_password, users_create, users_delete, users_index, users_login, users_notes,
    users_notes_archived, users_notes_archived_reorder, users_notes_create, users_notes_pinned,
    users_notes_pinned_reorder, users_notes_reorder, users_notes_trashed,
    users_notes_trashed_clear, users_show, users_update,
};

mod auth;
mod imports;
mod notes;
mod sessions;
mod users;

// MARK: Handlers
pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "PlaatNotes API v",
        env!("CARGO_PKG_VERSION")
    )))
}

pub(crate) fn not_found(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_status(Status::NotFound))
}

// MARK: Macros

/// Unwrap the authenticated user from context. All callers must be behind `auth_required_pre_layer`.
macro_rules! require_auth {
    ($ctx:expr) => {
        match $ctx.auth_user.as_ref() {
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
            return Ok(
                small_http::Response::with_status(small_http::Status::BadRequest)
                    .json(crate::api::Report::from(report)),
            );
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
            return Ok(
                small_http::Response::with_status(small_http::Status::BadRequest)
                    .json(crate::api::Report::from(report)),
            );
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
            return Ok(
                small_http::Response::with_status(small_http::Status::BadRequest)
                    .json(crate::api::Report::from(report)),
            );
        }
        body
    }};
}

pub(crate) use parse_body;
pub(crate) use parse_body_ctx;
pub(crate) use parse_index_query;
pub(crate) use require_auth;

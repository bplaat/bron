/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The requests of the API, see openapi.yaml of the server.

use small_http::{Request, Response};
use uuid::Uuid;

pub(crate) mod library;
pub mod media;
pub(crate) mod playlists;
pub(crate) mod user_data;

// MARK: Utils
/// Parse a UUID path parameter
fn parse_path_id(req: &Request, name: &str) -> Option<Uuid> {
    req.params.get(name).and_then(|id| id.parse().ok())
}

/// A validation report with one error
fn field_error(field: &str, code: &str) -> Response {
    let mut report = validate::Report::new();
    report.insert_error(field, code);
    bad_request(report)
}

fn bad_request(report: validate::Report) -> Response {
    Response::with_status(small_http::Status::BadRequest).json(crate::api::Report::from(report))
}

// MARK: Macros

/// Parse a UUID path parameter, an invalid one is not found
macro_rules! require_path_id {
    ($req:expr, $name:literal) => {
        match crate::controllers::parse_path_id($req, $name) {
            Some(id) => id,
            None => return Ok(Response::with_status(Status::NotFound)),
        }
    };
}

/// The user of a request to its own data, nobody else can see or change it
macro_rules! require_own_data {
    ($req:expr, $ctx:expr) => {{
        if crate::controllers::parse_path_id($req, "user_id") != Some($ctx.user.id) {
            return Ok(Response::with_status(Status::Forbidden));
        }
        $ctx.user
    }};
}

/// Parse and validate the query parameters of a list
macro_rules! parse_index_query {
    ($req:expr) => {{
        use validate::Validate as _;
        let query = $req.url.query().unwrap_or_default();
        let Ok(query) = serde_urlencoded::from_str::<crate::models::IndexQuery>(query) else {
            return Ok(Response::with_status(Status::BadRequest));
        };
        if let Err(report) = query.validate() {
            return Ok(crate::controllers::bad_request(report));
        }
        query
    }};
}

/// Parse a JSON body, `$type` is an API struct
macro_rules! parse_body {
    ($req:expr, $type:ty) => {
        match $req.parse_body::<$type>() {
            Ok(body) => body,
            Err(status) => return Ok(Response::with_status(status)),
        }
    };
}

pub(crate) use parse_body;
pub(crate) use parse_index_query;
pub(crate) use require_own_data;
pub(crate) use require_path_id;

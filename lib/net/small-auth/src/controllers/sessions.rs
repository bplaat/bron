/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::{execute_args, preprocess_fts_query, query_args};
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use uuid::Uuid;

use crate::controllers::users::{get_user, parse_user_id};
use crate::controllers::{not_found, parse_index_query, require_auth};
use crate::models::IndexQuery;
use crate::models::session::{Session, policies};
use crate::models::user::UserRole;
use crate::{Auth, api};

/// The columns of the sessions_fts table, which searches can filter on like `ip_city:Amsterdam`
const SEARCH_COLUMNS: [&str; 5] = [
    "ip_address",
    "ip_country",
    "ip_city",
    "client_name",
    "client_os",
];

// MARK: Handlers
pub(crate) fn sessions_index(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    if !policies::can_index(auth_user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    let query = parse_index_query!(req);
    let (total, sessions) = list_all_sessions(ctx, &query)?;

    Ok(Response::with_json(api::SessionIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: sessions,
    }))
}

pub(crate) fn sessions_show(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get session
    let session_id = match parse_session_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let session = match get_session(session_id, ctx)? {
        Some(session) => session,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_show(auth_user, &session) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Return session
    Ok(Response::with_json(api::Session::from(session)))
}

pub(crate) fn sessions_delete(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get session
    let session_id = match parse_session_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let session = match get_session(session_id, ctx)? {
        Some(session) => session,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_delete(auth_user, &session) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    if auth_user.role == UserRole::Admin {
        ctx.database
            .execute("DELETE FROM sessions WHERE id = ?", session.id)?;
    } else {
        let now = Timestamp::now();
        execute_args!(
            ctx.database,
            "UPDATE sessions SET expires_at = :now, updated_at = :now WHERE id = :id",
            Args {
                now: now,
                id: session.id
            }
        )?;
    }

    // Success response
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn users_sessions(req: &Request, ctx: &Auth) -> Result<Response> {
    sessions_for_user(req, ctx)
}

// MARK: Utils
fn list_sessions(
    ctx: &Auth,
    user_id: Uuid,
    query: &IndexQuery,
) -> Result<(i64, Vec<api::Session>)> {
    let now = Timestamp::now();
    let offset = (query.page - 1) * query.limit;
    if let Some(q) = query.query.as_deref().filter(|s| !s.is_empty()) {
        let fts_query = preprocess_fts_query(q, &SEARCH_COLUMNS);
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ? AND id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH ?)",
            (user_id, now, fts_query.clone()),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE user_id = :user_id AND expires_at > :now AND id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH :fts_query) ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { user_id: user_id, now: now, fts_query: fts_query, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    } else {
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ?",
            (user_id, now),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE user_id = :user_id AND expires_at > :now ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { user_id: user_id, now: now, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    }
}

fn list_all_sessions(ctx: &Auth, query: &IndexQuery) -> Result<(i64, Vec<api::Session>)> {
    let offset = (query.page - 1) * query.limit;
    if let Some(q) = query.query.as_deref().filter(|s| !s.is_empty()) {
        let fts_query = preprocess_fts_query(q, &SEARCH_COLUMNS);
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH ?)",
            fts_query.clone(),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH :fts_query) ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { fts_query: fts_query, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    } else {
        let total = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM sessions", ())?;
        let sessions = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions ORDER BY created_at DESC LIMIT :limit OFFSET :offset",
                Session::columns()
            ),
            Args {
                limit: query.limit,
                offset: offset
            }
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    }
}

fn sessions_for_user(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);
    let query = parse_index_query!(req);

    // Get target user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !crate::models::user::policies::can_show(auth_user, &user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    let (total, sessions) = list_sessions(ctx, user.id, &query)?;

    Ok(Response::with_json(api::SessionIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: sessions,
    }))
}

fn parse_session_id(req: &Request) -> Result<Uuid> {
    match req
        .params
        .get("session_id")
        .and_then(|id| id.parse::<Uuid>().ok())
    {
        Some(id) => Ok(id),
        None => anyhow::bail!("Invalid UUID"),
    }
}

fn get_session(session_id: Uuid, ctx: &Auth) -> Result<Option<Session>> {
    Ok(ctx
        .database
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE id = ? LIMIT 1",
                Session::columns()
            ),
            session_id,
        )?
        .next()
        .transpose()?)
}

// MARK: Tests
#[cfg(test)]
mod test;

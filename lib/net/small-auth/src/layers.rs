/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use small_http::{Request, Response, Status};

use crate::HasAuth;
use crate::consts::{SESSION_EXPIRY_SECONDS, SESSION_REFRESH_THRESHOLD_SECONDS};
use crate::crypto::hash_token;
use crate::models::session::Session;
use crate::models::user::User;

// MARK: Auth optional
/// Set the user of the request when it has a valid session token
pub fn auth_optional_pre_layer<C: HasAuth>(req: &Request, ctx: &mut C) -> Result<Option<Response>> {
    let Some(authorization) = req.headers.get("Authorization") else {
        return Ok(None);
    };
    let Some(token) = authorization.strip_prefix("Bearer ") else {
        return Ok(None);
    };

    if let Some((session, user)) = lookup_session_and_user(token.trim(), &ctx.auth().database)? {
        let auth = ctx.auth_mut();
        auth.session = Some(session);
        auth.user = Some(user);
    }

    Ok(None)
}

// MARK: Auth required
/// Set the user of the request, stops requests without a valid session token
pub fn auth_required_pre_layer<C: HasAuth>(req: &Request, ctx: &mut C) -> Result<Option<Response>> {
    let authorization = match req.headers.get("Authorization") {
        Some(authorization) => authorization,
        None => {
            return Ok(Some(Response::new().status(Status::Unauthorized)));
        }
    };
    let token = match authorization.strip_prefix("Bearer ") {
        Some(t) => t.trim(),
        None => {
            return Ok(Some(Response::new().status(Status::Unauthorized)));
        }
    };

    match lookup_session_and_user(token, &ctx.auth().database)? {
        Some((session, user)) => {
            let auth = ctx.auth_mut();
            auth.session = Some(session);
            auth.user = Some(user);
            Ok(None)
        }
        None => Ok(Some(Response::new().status(Status::Unauthorized))),
    }
}

// MARK: Utils
fn lookup_session_and_user(token: &str, db: &Connection) -> Result<Option<(Session, User)>> {
    let Some(session) = db
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE token_hash = ? AND expires_at > ? LIMIT 1",
                Session::columns()
            ),
            (hash_token(token), Timestamp::now()),
        )?
        .next()
        .transpose()?
    else {
        return Ok(None);
    };

    let Some(user) = db
        .query::<User>(
            format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
            session.user_id,
        )?
        .next()
        .transpose()?
    else {
        return Ok(None);
    };

    // Sliding-window refresh: extend expiry when less than SESSION_REFRESH_THRESHOLD_SECONDS remain
    let refresh_threshold =
        Timestamp::now() + Duration::from_secs(SESSION_REFRESH_THRESHOLD_SECONDS);
    if session.expires_at < refresh_threshold {
        let new_expires_at = Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS);
        db.execute(
            "UPDATE sessions SET expires_at = ? WHERE id = ?",
            (new_expires_at, session.id),
        )?;
    }

    Ok(Some((session, user)))
}

// MARK: Tests
#[cfg(test)]
mod test;

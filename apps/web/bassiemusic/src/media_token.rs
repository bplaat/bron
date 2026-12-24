/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The token in the urls of audio and image elements, which can not send an `Authorization` header.

use anyhow::Result;
use base64::prelude::*;
use bsql::Connection;
use hmac::hmac;
use jiff::Timestamp;
use sha2::Sha256;
use small_web_framework::auth::{Session, ct_eq};
use uuid::Uuid;

const WEEK_SECONDS: i64 = 7 * 24 * 60 * 60;

/// The media token of a session and when it expires, which is after one to two weeks. It stays the
/// same for a week, so that browsers can cache the urls.
pub fn create(session: &Session, now: Timestamp) -> Result<(String, Timestamp)> {
    let expires_at = (now.as_second() / WEEK_SECONDS + 2) * WEEK_SECONDS;
    let payload = format!("{}.{expires_at}", session.id);
    let signature = sign(&session.token_hash, &payload);
    Ok((
        format!("{payload}.{signature}"),
        Timestamp::from_second(expires_at)?,
    ))
}

/// Whether the media token is valid and its session did not end
pub(crate) fn is_valid(database: &Connection, token: &str, now: Timestamp) -> Result<bool> {
    let Some((payload, signature)) = token.rsplit_once('.') else {
        return Ok(false);
    };
    let Some((session_id, expires_at)) = payload.split_once('.') else {
        return Ok(false);
    };
    let (Ok(session_id), Ok(expires_at)) = (session_id.parse::<Uuid>(), expires_at.parse::<i64>())
    else {
        return Ok(false);
    };
    if expires_at <= now.as_second() {
        return Ok(false);
    }
    // The sessions of deleted users are deleted
    let token_hash = database.query_first::<String>(
        "SELECT token_hash FROM sessions WHERE id = ? AND expires_at > ?",
        (session_id, now),
    )?;
    Ok(token_hash.is_some_and(|token_hash| ct_eq(&sign(&token_hash, payload), signature)))
}

/// The hash of the session token is only in the database, so it is the key
fn sign(token_hash: &str, payload: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(hmac::<Sha256>(
        token_hash.as_bytes(),
        format!("bassiemusic-media.{payload}").as_bytes(),
    ))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use small_web_framework::auth::UserRole;

    use super::*;
    use crate::test_utils::{Client, context, library};

    #[test]
    fn test_media_token() {
        let ctx = context(&library());
        let user = Client::new(&ctx, UserRole::Normal).user;
        let database = &ctx.auth.database;
        let session = database
            .query_first::<Session>(
                format!(
                    "SELECT {} FROM sessions WHERE user_id = ?",
                    Session::columns()
                ),
                user.id,
            )
            .unwrap()
            .unwrap();
        let now = Timestamp::now();
        let (token, expires_at) = create(&session, now).unwrap();
        let is_valid = |token: &str, now| is_valid(database, token, now).unwrap();
        assert!(is_valid(&token, now));

        // The url is stable, and the token is valid for at least a week
        let start = Timestamp::from_second(WEEK_SECONDS * 3000).unwrap();
        let end = start + Duration::from_secs(WEEK_SECONDS as u64 - 1);
        assert_eq!(
            create(&session, start).unwrap(),
            create(&session, end).unwrap()
        );
        assert!(expires_at > now + Duration::from_secs(WEEK_SECONDS as u64));
        assert!(!is_valid(&token, expires_at));

        // Changed tokens
        let (payload, signature) = token.rsplit_once('.').unwrap();
        let (_, expiry) = payload.split_once('.').unwrap();
        for wrong in [
            String::new(),
            "..".to_string(),
            payload.to_string(),
            format!("{payload}."),
            format!("{payload}.{}", &signature[1..]),
            format!("{payload}0.{signature}"),
            format!("{}.{expiry}.{signature}", Uuid::now_v7()),
        ] {
            assert!(!is_valid(&wrong, now), "{wrong}");
        }

        // The end of the session
        database
            .execute("UPDATE sessions SET expires_at = ?", now)
            .unwrap();
        assert!(!is_valid(&token, now));
    }
}

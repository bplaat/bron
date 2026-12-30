/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Tokens of password reset links, stored hashed in the `password_resets` table of the app. A
//! link works once, all links of the user stop working when one is used.

use std::time::Duration;

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use uuid::Uuid;

use crate::auth::crypto::{hash_token, random_token};

/// Seconds a password reset link is valid (1 hour)
pub const EXPIRY_SECONDS: u64 = 60 * 60;

// Seconds before another link can be sent to a user (1 minute)
const RESEND_SECONDS: u64 = 60;

/// Create a token for the user, returns `None` when one was just created
pub fn create(db: &Connection, user_id: Uuid) -> Result<Option<String>> {
    let now = Timestamp::now();
    db.transaction(|db| {
        db.execute("DELETE FROM password_resets WHERE expires_at <= ?", now)?;
        if db.query_some::<bool>(
            "SELECT EXISTS (SELECT 1 FROM password_resets WHERE user_id = ? AND created_at > ?)",
            (user_id, now - Duration::from_secs(RESEND_SECONDS)),
        )? {
            return Ok(None);
        }
        let token = random_token();
        db.execute(
            "INSERT INTO password_resets (id, user_id, token_hash, expires_at, created_at) VALUES (?, ?, ?, ?, ?)",
            (
                Uuid::now_v7(),
                user_id,
                hash_token(&token),
                now + Duration::from_secs(EXPIRY_SECONDS),
                now,
            ),
        )?;
        Ok(Some(token))
    })
}

/// The user of a valid token
pub fn find(db: &Connection, token: &str) -> Result<Option<Uuid>> {
    Ok(db
        .query::<Uuid>(
            "SELECT user_id FROM password_resets WHERE token_hash = ? AND expires_at > ? LIMIT 1",
            (hash_token(token), Timestamp::now()),
        )?
        .next()
        .transpose()?)
}

/// Drop all links of a user, call this when the password or email of the user changes
pub fn revoke(db: &Connection, user_id: Uuid) -> Result<()> {
    db.execute("DELETE FROM password_resets WHERE user_id = ?", user_id)?;
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    fn test_database() -> Connection {
        let db = Connection::open_sqlite_memory().unwrap();
        db.execute_script(
            "CREATE TABLE password_resets(
                id BLOB PRIMARY KEY,
                user_id BLOB NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                expires_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            ) STRICT",
        )
        .unwrap();
        db
    }

    #[test]
    fn test_token_is_found_until_revoked() {
        let db = test_database();
        let user_id = Uuid::now_v7();
        let token = create(&db, user_id).unwrap().unwrap();
        assert_eq!(find(&db, &token).unwrap(), Some(user_id));
        assert_eq!(find(&db, &hash_token(&token)).unwrap(), None);
        revoke(&db, user_id).unwrap();
        assert_eq!(find(&db, &token).unwrap(), None);
    }

    #[test]
    fn test_token_expires() {
        let db = test_database();
        let token = create(&db, Uuid::now_v7()).unwrap().unwrap();
        db.execute(
            "UPDATE password_resets SET expires_at = ?",
            Timestamp::now(),
        )
        .unwrap();
        assert_eq!(find(&db, &token).unwrap(), None);
    }

    #[test]
    fn test_create_is_limited_per_user() {
        let db = test_database();
        let user_id = Uuid::now_v7();
        let first = create(&db, user_id).unwrap().unwrap();
        assert!(create(&db, user_id).unwrap().is_none());
        assert!(create(&db, Uuid::now_v7()).unwrap().is_some());

        // A later link doesn't break the earlier one
        db.execute(
            "UPDATE password_resets SET created_at = ?",
            Timestamp::now() - Duration::from_secs(RESEND_SECONDS),
        )
        .unwrap();
        assert!(create(&db, user_id).unwrap().is_some());
        assert_eq!(find(&db, &first).unwrap(), Some(user_id));
    }
}

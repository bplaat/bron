/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;
use std::time::Duration;

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;

// Seconds between cleanups (1 hour)
const CLEANUP_INTERVAL_SECONDS: u64 = 60 * 60;

// Seconds used codes are kept after expiry, so their reuse still revokes their tokens (1 day)
const USED_CODE_RETENTION_SECONDS: u64 = 24 * 60 * 60;

// Seconds audit log entries are kept (90 days)
const EVENT_RETENTION_SECONDS: u64 = 90 * 24 * 60 * 60;

/// Remove expired sessions, codes and tokens and old audit log entries
pub(crate) fn cleanup(db: &Connection) -> Result<()> {
    let now = Timestamp::now();
    db.execute("DELETE FROM sessions WHERE expires_at < ?", now)?;
    db.execute("DELETE FROM proxy_sessions WHERE expires_at < ?", now)?;
    db.execute("DELETE FROM tokens WHERE expires_at < ?", now)?;
    db.execute("DELETE FROM email_verifications WHERE expires_at < ?", now)?;
    db.execute("DELETE FROM password_resets WHERE expires_at < ?", now)?;
    db.execute(
        "DELETE FROM auth_codes WHERE expires_at < ?",
        now - Duration::from_secs(USED_CODE_RETENTION_SECONDS),
    )?;
    db.execute(
        "DELETE FROM events WHERE created_at < ?",
        now - Duration::from_secs(EVENT_RETENTION_SECONDS),
    )?;
    Ok(())
}

pub(crate) fn start_cleanup_task(db: Connection) {
    thread::Builder::new()
        .name("cleanup".to_string())
        .spawn(move || {
            loop {
                if let Err(err) = cleanup(&db) {
                    log::error!("Cleanup failed: {err:#}");
                }
                thread::sleep(Duration::from_secs(CLEANUP_INTERVAL_SECONDS));
            }
        })
        .expect("Failed to spawn cleanup thread");
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::context::{Context, DatabaseHelpers};
    use crate::models::Session;
    use crate::test_utils::insert_test_user;

    #[test]
    fn test_cleanup_removes_expired_sessions() {
        let ctx = Context::with_test_database().unwrap();
        let user = insert_test_user(&ctx, "alice");
        ctx.database
            .insert_session(&Session {
                user_id: user.id,
                token_hash: "expired".to_string(),
                expires_at: Timestamp::now() - Duration::from_secs(1),
                ..Default::default()
            })
            .unwrap();
        cleanup(&ctx.database).unwrap();
        let count = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM sessions", ())
            .unwrap();
        assert_eq!(count, 0);
    }
}

/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;

use anyhow::Result;
use bsql::{Connection, run_migrations};
use jiff::Timestamp;
use small_web_framework::auth::{Auth, AuthOptions, HasAuth};
use uuid::Uuid;

use crate::models::{Account, Group};

const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "Plaat2FA",
    oidc_login_cookie: Some("plaat2fa_oidc_login"),
    session_cookie: Some("plaat2fa_session"),
    app_logins: true,
    // Whoever reads the mail of a user could otherwise get all their codes
    password_reset: false,
    login_alerts: true,
};

// MARK: Context
#[derive(Clone)]
pub(crate) struct Context {
    pub database: Connection,
    pub auth: Auth,
}

impl HasAuth for Context {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn auth_mut(&mut self) -> &mut Auth {
        &mut self.auth
    }
}

impl Context {
    /// The context of the database in `DATA_PATH`, for the `SERVER_ORIGIN`
    pub(crate) fn from_env() -> Result<Self> {
        let path = small_web_framework::data_path()?.join("database.db");
        let server_origin = env::var("SERVER_ORIGIN").unwrap_or_else(|_| "*".to_string());
        let database = small_web_framework::open_database(path)?;
        run_migrations!(database, "src/migrations")?;
        Ok(Self {
            auth: Auth::from_env(AUTH_OPTIONS, database.clone(), server_origin)?,
            database,
        })
    }

    /// A context with an empty in memory database for tests
    pub(crate) fn with_test_database() -> Result<Self> {
        let database = small_web_framework::open_test_database()?;
        run_migrations!(database, "src/migrations")?;
        Ok(Self {
            auth: Auth::new(AUTH_OPTIONS, database.clone()),
            database,
        })
    }
}

// MARK: Database helpers
pub(crate) trait DatabaseHelpers {
    fn insert_group(&self, group: Group) -> Result<()>;
    fn insert_account(&self, account: Account) -> Result<()>;
    fn append_accounts(&self, user_id: Uuid, accounts: Vec<Account>) -> Result<usize>;
}

impl DatabaseHelpers for Connection {
    fn insert_group(&self, group: Group) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO groups ({}) VALUES ({})",
                Group::columns(),
                Group::values()
            ),
            group,
        )?;
        Ok(())
    }

    fn insert_account(&self, account: Account) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO accounts ({}) VALUES ({})",
                Account::columns(),
                Account::values()
            ),
            account,
        )?;
        Ok(())
    }

    /// Insert accounts for a user after its existing accounts in one transaction
    fn append_accounts(&self, user_id: Uuid, accounts: Vec<Account>) -> Result<usize> {
        let count = accounts.len();
        self.transaction(|db| -> Result<()> {
            let first_position = next_position(db, "accounts", user_id)?;
            for (position, account) in (first_position..).zip(accounts) {
                db.insert_account(Account {
                    user_id,
                    position,
                    ..account
                })?;
            }
            Ok(())
        })?;
        Ok(count)
    }
}

/// Delete a group or account and remember the deletion for syncing clients
pub(crate) fn delete_synced(db: &Connection, table: &str, user_id: Uuid, id: Uuid) -> Result<()> {
    db.execute(format!("DELETE FROM {table} WHERE id = ?"), id)?;
    db.execute(
        "INSERT OR REPLACE INTO deletions (id, user_id, deleted_at) VALUES (?, ?, ?)",
        (id, user_id, Timestamp::now()),
    )?;
    Ok(())
}

/// The position after the last row of a user in `table`
pub(crate) fn next_position(db: &Connection, table: &str, user_id: Uuid) -> Result<i64> {
    Ok(db.query_some::<i64>(
        format!("SELECT COALESCE(MAX(position) + 1, 0) FROM {table} WHERE user_id = ?"),
        user_id,
    )?)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migration_hashes_session_tokens() {
        let database = Connection::open_sqlite_memory().unwrap();
        database
            .execute_script(include_str!("migrations/v1__create_base_tables.sql"))
            .unwrap();
        database
            .execute_script(
                "INSERT INTO users (id, first_name, last_name, email, password, theme, language, role, created_at, updated_at)
                    VALUES (x'01', 'Test', 'User', 'test@example.com', '!', 0, 'en', 0, 1, 1);
                INSERT INTO sessions (id, user_id, token, ip_address, expires_at, created_at, updated_at)
                    VALUES (x'02', x'01', 'secret', '127.0.0.1', 9999999999, 1, 1),
                        (x'03', x'01', 'expired', '127.0.0.1', 5, 1, 1);",
            )
            .unwrap();
        database
            .execute_script(include_str!("migrations/v3__add_password_resets.sql"))
            .unwrap();

        // The old sessions stay as history, without their tokens
        let count = |condition: &str| {
            database
                .query_some::<i64>(
                    format!("SELECT COUNT(*) FROM sessions WHERE {condition}"),
                    (),
                )
                .unwrap()
        };
        assert_eq!(count("token_hash IN ('02', '03')"), 2);
        assert_eq!(count("expires_at > unixepoch()"), 0);
        assert_eq!(count("expires_at = 5"), 1);
    }

    #[test]
    fn test_migration_ends_unchecked_oidc_sessions() {
        let database = Connection::open_sqlite_memory().unwrap();
        for script in [
            include_str!("migrations/v1__create_base_tables.sql"),
            include_str!("migrations/v3__add_password_resets.sql"),
        ] {
            database.execute_script(script).unwrap();
        }
        database
            .execute_script(
                "INSERT INTO users (id, first_name, last_name, email, password, oidc_subject, theme, language, role, created_at, updated_at)
                    VALUES (x'01', 'Oidc', 'User', 'oidc@example.com', '!', 'subject', 0, 'en', 0, 1, 1),
                        (x'02', 'Password', 'User', 'password@example.com', '!', NULL, 0, 'en', 0, 1, 1);
                INSERT INTO sessions (id, user_id, token_hash, ip_address, expires_at, created_at, updated_at)
                    VALUES (x'03', x'01', 'oidc', '127.0.0.1', 9999999999, 1000, 1000),
                        (x'04', x'02', 'password', '127.0.0.1', 9999999999, 1000, 1000);",
            )
            .unwrap();
        database
            .execute_script(include_str!("migrations/v4__add_oidc_session_checks.sql"))
            .unwrap();

        // Sessions of OIDC users have no refresh token, so they end 2 weeks after login
        let expires_at = |token_hash: &str| {
            database
                .query_some::<i64>(
                    "SELECT expires_at FROM sessions WHERE token_hash = ?",
                    token_hash.to_string(),
                )
                .unwrap()
        };
        assert_eq!(expires_at("oidc"), 1000 + 14 * 24 * 60 * 60);
        assert_eq!(expires_at("password"), 9_999_999_999);
    }
}

/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use bsql::{Bind, Connection, run_migrations};
use small_web_framework::auth::{Auth, AuthOptions, HasAuth};

use crate::api;
use crate::models::Note;
use crate::push::Push;

const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "PlaatNotes",
    oidc_login_cookie: Some("plaatnotes_oidc_login"),
    app_logins: true,
    password_reset: true,
    login_alerts: false,
};

// MARK: Context
#[derive(Clone)]
pub(crate) struct Context {
    pub database: Connection,
    pub auth: Auth,
    pub push: Push,
    /// The Firebase project of the web app, which gets push notifications with it
    pub firebase_web_config: Option<api::FirebaseWebConfig>,
    /// The folder of the drop files
    pub drops_path: PathBuf,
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
        let data_path = small_web_framework::data_path()?;
        let server_origin = env::var("SERVER_ORIGIN").unwrap_or_else(|_| "*".to_string());
        let database = small_web_framework::open_database(data_path.join("database.db"))?;
        run_migrations!(database, "src/migrations")?;
        let firebase_web_config = env::var("FIREBASE_WEB_CONFIG")
            .ok()
            .filter(|config| !config.trim().is_empty())
            .map(|config| serde_json::from_str(&config))
            .transpose()
            .context("FIREBASE_WEB_CONFIG is not a Firebase web app config")?;
        let drops_path = data_path.join("drops");
        std::fs::create_dir_all(&drops_path)
            .with_context(|| format!("Can't create {}", drops_path.display()))?;
        Ok(Self {
            auth: Auth::from_env(AUTH_OPTIONS, database.clone(), server_origin)?,
            database,
            push: Push::from_env()?,
            firebase_web_config,
            drops_path,
        })
    }

    /// A context with an empty in memory database for tests
    pub(crate) fn with_test_database() -> Result<Self> {
        let database = small_web_framework::open_test_database()?;
        run_migrations!(database, "src/migrations")?;
        let drops_path = env::temp_dir().join(format!("plaatnotes-drops-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&drops_path)?;
        Ok(Self {
            auth: Auth::new(AUTH_OPTIONS, database.clone()),
            database,
            push: Push::default(),
            firebase_web_config: None,
            drops_path,
        })
    }
}

// MARK: Database helpers
pub(crate) trait DatabaseHelpers {
    fn insert_note(&self, note: Note) -> Result<()>;

    /// Delete the notes that match `condition` and remember the deletions for syncing clients,
    /// returns the number of deleted notes. Call it in a transaction
    fn delete_notes(&self, condition: &str, params: impl Bind + Clone) -> Result<u64>;
}

impl DatabaseHelpers for Connection {
    fn insert_note(&self, note: Note) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO notes ({}) VALUES ({})",
                Note::columns(),
                Note::values()
            ),
            note,
        )?;
        Ok(())
    }

    fn delete_notes(&self, condition: &str, params: impl Bind + Clone) -> Result<u64> {
        self.execute(
            format!(
                "INSERT OR REPLACE INTO deletions (id, user_id, deleted_at) SELECT id, user_id, unixepoch() FROM notes WHERE {condition}"
            ),
            params.clone(),
        )?;
        Ok(self
            .execute(format!("DELETE FROM notes WHERE {condition}"), params)?
            .affected_rows)
    }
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
            .execute_script(include_str!("migrations/v6__add_password_resets.sql"))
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
}

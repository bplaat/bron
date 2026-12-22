/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use anyhow::{Context as _, Result};
use bsql::{Connection, PoolOptions, SqliteMode, run_migrations};
use jiff::Timestamp;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::consts::UNUSABLE_PASSWORD_HASH;
use crate::models::{Account, Group, Session, User, UserRole};
use crate::oidc::{AppLogins, AuthConfig};
use crate::utils::password_hash;

// MARK: Context
#[derive(Clone)]
pub(crate) struct Context {
    pub server_origin: String,
    pub database: Connection,
    pub auth_session: Option<Session>,
    pub auth_user: Option<User>,
    pub update_target_user_id: Option<Uuid>,
    pub login_attempts: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
    pub maxminddb_reader: Arc<OnceLock<maxminddb::Reader<Vec<u8>>>>,
    pub trusted_proxies: Arc<[IpAddr]>,
    pub auth_config: Arc<AuthConfig>,
    pub oidc_app_logins: Arc<AppLogins>,
    pub is_e2e: bool,
}

impl Context {
    #[allow(dead_code)]
    pub(crate) fn with_database(path: impl AsRef<Path>, server_origin: String) -> Result<Self> {
        log::info!("Using database at {}", path.as_ref().display());
        let database =
            Connection::open_sqlite(path.as_ref(), SqliteMode::ReadWrite, PoolOptions::default())?;
        database.execute_script("PRAGMA foreign_keys = ON")?;
        database.enable_wal_logging()?;
        log::info!("Running database migrations...");
        run_migrations!(database, "src/migrations")?;
        let auth_config = AuthConfig::from_env(&server_origin)?;
        let admin_seed = match std::env::var("ADMIN_SEED") {
            Ok(value) => value
                .parse()
                .with_context(|| format!("invalid ADMIN_SEED: {value}"))?,
            Err(_) => true,
        };
        if admin_seed {
            database_seed(&database, auth_config.password_enabled)?;
        }
        Ok(Self {
            auth_config: Arc::new(auth_config),
            server_origin,
            database,
            auth_session: None,
            auth_user: None,
            update_target_user_id: None,
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            oidc_app_logins: Arc::default(),
            maxminddb_reader: Arc::new(OnceLock::new()),
            trusted_proxies: trusted_proxies_from_env()?,
            is_e2e: false,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_test_database() -> Result<Self> {
        let database = Connection::open_sqlite_memory()?;
        database.execute_script("PRAGMA foreign_keys = ON")?;
        log::info!("Running database migrations...");
        run_migrations!(database, "src/migrations")?;
        Ok(Self {
            server_origin: "*".to_string(),
            database,
            auth_session: None,
            auth_user: None,
            update_target_user_id: None,
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            oidc_app_logins: Arc::default(),
            maxminddb_reader: Arc::new(OnceLock::new()),
            trusted_proxies: Arc::from([]),
            auth_config: Arc::new(AuthConfig::default()),
            is_e2e: false,
        })
    }

    pub(crate) fn with_e2e_database() -> Result<Self> {
        let database = Connection::open_sqlite_memory()?;
        database.execute_script("PRAGMA foreign_keys = ON")?;
        log::info!("Running database migrations...");
        run_migrations!(database, "src/migrations")?;
        database_seed(&database, true)?;
        Ok(Self {
            server_origin: "*".to_string(),
            database,
            auth_session: None,
            auth_user: None,
            update_target_user_id: None,
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            oidc_app_logins: Arc::default(),
            maxminddb_reader: Arc::new(OnceLock::new()),
            trusted_proxies: Arc::from([]),
            auth_config: Arc::new(AuthConfig::default()),
            is_e2e: true,
        })
    }
}

fn trusted_proxies_from_env() -> Result<Arc<[IpAddr]>> {
    let Some(value) = std::env::var("TRUSTED_PROXIES").ok() else {
        return Ok(Arc::from([]));
    };
    value
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .parse()
                .with_context(|| format!("invalid trusted proxy IP address: {value}"))
        })
        .collect::<Result<Vec<_>>>()
        .map(Arc::from)
}

// MARK: Database helpers
pub(crate) trait DatabaseHelpers {
    fn insert_user(&self, user: User) -> Result<()>;
    fn insert_session(&self, session: Session) -> Result<()>;
    fn insert_group(&self, group: Group) -> Result<()>;
    fn insert_account(&self, account: Account) -> Result<()>;
    fn append_accounts(&self, user_id: Uuid, accounts: Vec<Account>) -> Result<usize>;
}

impl DatabaseHelpers for Connection {
    fn insert_user(&self, user: User) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO users ({}) VALUES ({})",
                User::columns(),
                User::values()
            ),
            user,
        )?;
        Ok(())
    }

    fn insert_session(&self, session: Session) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO sessions ({}) VALUES ({})",
                Session::columns(),
                Session::values()
            ),
            session,
        )?;
        Ok(())
    }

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

    // Insert accounts for a user after its existing accounts in one transaction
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

fn database_seed(database: &Connection, password_enabled: bool) -> Result<()> {
    if database.query_some::<i64>("SELECT COUNT(id) FROM users", ())? == 0 {
        let admin_email =
            std::env::var("ADMIN_EMAIL").unwrap_or_else(|_| "admin@example.com".to_string());
        // Without password login the admin gets no default password, it links on OIDC login
        let password = match std::env::var("ADMIN_PASSWORD") {
            Ok(password) => password_hash(&Zeroizing::new(password)),
            Err(_) if !password_enabled => UNUSABLE_PASSWORD_HASH.to_string(),
            Err(_) => password_hash("Password123!"),
        };
        let user = User {
            first_name: "Admin".to_string(),
            last_name: "Admin".to_string(),
            email: admin_email,
            password,
            role: UserRole::Admin,
            ..Default::default()
        };
        database.insert_user(user)?;
        log::info!("Admin account created");
    }
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_database_seed_admin_password() {
        let database = Connection::open_sqlite_memory().unwrap();
        run_migrations!(database, "src/migrations").unwrap();
        database_seed(&database, false).unwrap();
        let password = database
            .query_some::<String>("SELECT password FROM users", ())
            .unwrap();
        assert_eq!(password, UNUSABLE_PASSWORD_HASH);

        let database = Connection::open_sqlite_memory().unwrap();
        run_migrations!(database, "src/migrations").unwrap();
        database_seed(&database, true).unwrap();
        let password = database
            .query_some::<String>("SELECT password FROM users", ())
            .unwrap();
        assert!(pbkdf2::password_verify("Password123!", &password).unwrap());
    }
}

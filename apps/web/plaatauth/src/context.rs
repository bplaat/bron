/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use bsql::{Connection, PoolOptions, SqliteMode, run_migrations};
use uuid::Uuid;

use crate::keys::SigningKeys;
use crate::mail::Mailer;
use crate::mfa::{MfaLogins, TotpSetups};
use crate::models::{Session, User, UserRole};
use crate::rate_limit::RateLimiter;

// MARK: Context
#[derive(Clone)]
pub(crate) struct Context {
    /// Public origin like `https://auth.example.com`, also the OIDC issuer
    pub server_origin: String,
    pub database: Connection,
    pub auth_session: Option<Session>,
    pub auth_user: Option<User>,
    /// The user or group being updated, so unique validators allow its own values
    pub update_target_id: Option<Uuid>,
    pub rate_limiter: Arc<RateLimiter>,
    pub mfa_logins: Arc<MfaLogins>,
    pub totp_setups: Arc<TotpSetups>,
    pub signing_keys: Arc<SigningKeys>,
    pub trusted_proxies: Arc<[IpAddr]>,
    pub mailer: Mailer,
}

impl Context {
    fn new(
        database: Connection,
        server_origin: String,
        trusted_proxies: Arc<[IpAddr]>,
        mailer: Mailer,
    ) -> Result<Self> {
        Ok(Self {
            signing_keys: Arc::new(SigningKeys::load_or_generate(&database)?),
            server_origin,
            database,
            auth_session: None,
            auth_user: None,
            update_target_id: None,
            rate_limiter: Arc::default(),
            mfa_logins: Arc::default(),
            totp_setups: Arc::default(),
            trusted_proxies,
            mailer,
        })
    }

    pub(crate) fn with_database(path: impl AsRef<Path>, server_origin: String) -> Result<Self> {
        log::info!("Using database at {}", path.as_ref().display());
        let database =
            Connection::open_sqlite(path.as_ref(), SqliteMode::ReadWrite, PoolOptions::default())?;
        database.execute_script("PRAGMA foreign_keys = ON")?;
        database.enable_wal_logging()?;
        log::info!("Running database migrations...");
        run_migrations!(database, "src/migrations")?;
        let mailer = Mailer::from_env(&server_origin)?;
        Self::new(database, server_origin, trusted_proxies_from_env()?, mailer)
    }

    pub(crate) fn with_memory_database(server_origin: String) -> Result<Self> {
        let database = Connection::open_sqlite_memory()?;
        database.execute_script("PRAGMA foreign_keys = ON")?;
        run_migrations!(database, "src/migrations")?;
        #[cfg(test)]
        crate::keys::test::insert_test_key(&database);
        Self::new(database, server_origin, Arc::from([]), Mailer::outbox())
    }

    #[cfg(test)]
    pub(crate) fn with_test_database() -> Result<Self> {
        Self::with_memory_database("http://localhost".to_string())
    }

    /// Whether cookies get the Secure flag and `__Host-` prefix, only over HTTPS
    pub(crate) fn is_secure(&self) -> bool {
        self.server_origin.starts_with("https://")
    }
}

/// Read and check the public origin, without a trailing slash
pub(crate) fn server_origin_from_env() -> Result<String> {
    let origin = std::env::var("SERVER_ORIGIN")
        .context("SERVER_ORIGIN must be set to the public origin, like https://auth.example.com")?;
    let origin = origin.trim_end_matches('/').to_string();
    match crate::models::app::url_origin(&origin) {
        Some(parsed) if parsed == origin && origin.starts_with("http") => {}
        _ => bail!("SERVER_ORIGIN must be an origin without path, like https://auth.example.com"),
    }
    if !origin.starts_with("https://") {
        log::warn!("SERVER_ORIGIN is not HTTPS, cookies are sent without the Secure flag");
    }
    Ok(origin)
}

fn trusted_proxies_from_env() -> Result<Arc<[IpAddr]>> {
    let Ok(value) = std::env::var("TRUSTED_PROXIES") else {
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
    fn insert_user(&self, user: &User) -> Result<()>;
    fn insert_session(&self, session: &Session) -> Result<()>;
}

impl DatabaseHelpers for Connection {
    fn insert_user(&self, user: &User) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO users ({}) VALUES ({})",
                User::columns(),
                User::values()
            ),
            user.clone(),
        )?;
        Ok(())
    }

    fn insert_session(&self, session: &Session) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO sessions ({}) VALUES ({})",
                Session::columns(),
                Session::values()
            ),
            session.clone(),
        )?;
        Ok(())
    }
}

/// Create the first admin on a database without users. Without `ADMIN_PASSWORD` a random
/// password is generated and logged once.
pub(crate) fn seed_admin(database: &Connection) -> Result<()> {
    if database.query_some::<i64>("SELECT COUNT(id) FROM users", ())? != 0 {
        return Ok(());
    }
    let password = match std::env::var("ADMIN_PASSWORD") {
        Ok(password) => password,
        Err(_) => {
            let password = crate::crypto::random_token();
            log::warn!("Created admin with generated password: {password}");
            password
        }
    };
    let username = std::env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());
    database.insert_user(&User {
        email: std::env::var("ADMIN_EMAIL").unwrap_or_else(|_| format!("{username}@localhost")),
        name: "Admin".to_string(),
        username,
        password: crate::crypto::password_hash(&password),
        role: UserRole::Admin,
        ..Default::default()
    })?;
    log::info!("Admin account created");
    Ok(())
}

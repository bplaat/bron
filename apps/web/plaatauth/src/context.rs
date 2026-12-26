/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use bsql::{Connection, run_migrations};
use small_http::{HttpError, Status};
use small_web_framework::auth::RateLimiter;
use small_web_framework::mail::Mailer;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::keys::SigningKeys;
use crate::mfa::{MfaLogins, TotpSetups};
use crate::models::{Session, User, UserRole};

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

    /// The context of the database in `DATA_PATH`, for the `SERVER_ORIGIN`
    pub(crate) fn from_env() -> Result<Self> {
        let path = small_web_framework::data_path()?.join("database.db");
        let server_origin = server_origin_from_env()?;
        let database = small_web_framework::open_database(path)?;
        log::info!("Running database migrations...");
        run_migrations!(database, "src/migrations")?;
        let mailer = Mailer::from_env("PlaatAuth")?;
        Self::new(
            database,
            server_origin,
            small_http::trusted_proxies_from_env()?.into(),
            mailer,
        )
    }

    pub(crate) fn with_memory_database(server_origin: String) -> Result<Self> {
        let database = small_web_framework::open_test_database()?;
        run_migrations!(database, "src/migrations")?;
        #[cfg(test)]
        crate::keys::tests::insert_test_key(&database);
        Self::new(database, server_origin, Arc::from([]), Mailer::outbox())
    }

    #[cfg(test)]
    pub(crate) fn with_test_database() -> Result<Self> {
        Self::with_memory_database("http://localhost".to_string())
    }

    /// The user and session of the request, a `401 Unauthorized` without them
    pub(crate) fn require_auth(&self) -> Result<(&User, &Session), HttpError> {
        match (self.auth_user.as_ref(), self.auth_session.as_ref()) {
            (Some(user), Some(session)) => Ok((user, session)),
            _ => Err(Status::Unauthorized.into()),
        }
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
    let username = std::env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());
    let password = Zeroizing::new(match std::env::var("ADMIN_PASSWORD") {
        Ok(password) => password,
        Err(_) => {
            let password = crate::crypto::random_token();
            log::warn!(
                "Created admin {username} with generated password: {password}, change it after logging in"
            );
            password
        }
    });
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

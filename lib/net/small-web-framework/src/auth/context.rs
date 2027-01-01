/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};

use anyhow::{Context as _, Result, ensure};
use bsql::Connection;
use small_http::{HttpError, Request, Status};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::auth::consts::SESSION_EXPIRY_SECONDS;
use crate::auth::models::session::Session;
use crate::auth::models::user::{User, UserRole};
use crate::auth::oidc::{AppLogins, AuthConfig};
use crate::auth::password::{UNUSABLE_PASSWORD_HASH, password_hash};
use crate::auth::{RateLimiter, ip_database, random_token};
use crate::mail::{Mail, Mailer};

// MARK: AuthOptions
/// How an app uses its accounts
#[derive(Clone)]
pub struct AuthOptions {
    /// Name of the app in mails
    pub app_name: &'static str,
    /// Name of the cookie that holds a started OIDC login, `None` when the app has no OIDC login
    pub oidc_login_cookie: Option<&'static str>,
    /// Name of the HttpOnly session cookie of the web app, `None` when only bearer tokens log in
    pub session_cookie: Option<&'static str>,
    /// Whether native apps can log in with OIDC in the browser
    pub app_logins: bool,
    /// Whether users can reset their password by mail when `PASSWORD_RESET` isn't set
    pub password_reset: bool,
    /// Whether users get a mail when somebody logs in from a new device or country
    pub login_alerts: bool,
}

// MARK: Auth
/// The accounts of an app, part of its request context
#[derive(Clone)]
pub struct Auth {
    /// How the app uses its accounts
    pub options: AuthOptions,
    /// Public origin of the app, `*` when it isn't set
    pub server_origin: String,
    /// The database of the app
    pub database: Connection,
    /// Session of the request
    pub session: Option<Session>,
    /// User of the request
    pub user: Option<User>,
    /// Sends the mails of the app
    pub mailer: Mailer,
    pub(crate) update_target_user_id: Option<Uuid>,
    pub(crate) rate_limiter: Option<Arc<RateLimiter>>,
    pub(crate) maxminddb_reader: Arc<OnceLock<maxminddb::Reader<Vec<u8>>>>,
    pub(crate) trusted_proxies: Arc<[IpAddr]>,
    pub(crate) auth_config: Arc<AuthConfig>,
    pub(crate) oidc_app_logins: Arc<AppLogins>,
}

/// A request context with accounts
pub trait HasAuth: Clone + Send + Sync + 'static {
    /// The accounts of the app
    fn auth(&self) -> &Auth;
    /// The accounts of the app, to set the user of the request
    fn auth_mut(&mut self) -> &mut Auth;
}

impl HasAuth for Auth {
    fn auth(&self) -> &Auth {
        self
    }

    fn auth_mut(&mut self) -> &mut Auth {
        self
    }
}

impl Auth {
    /// Name of the session cookie, host-only with the `__Host-` prefix when served over https
    pub(crate) fn session_cookie_name(&self) -> Option<String> {
        let name = self.options.session_cookie?;
        Some(if self.server_origin.starts_with("https://") {
            format!("__Host-{name}")
        } else {
            name.to_string()
        })
    }

    /// The `Set-Cookie` value of the session cookie, an empty token removes it
    pub(crate) fn session_cookie(&self, token: &str) -> Option<String> {
        let max_age = if token.is_empty() {
            0
        } else {
            SESSION_EXPIRY_SECONDS
        };
        let secure = if self.server_origin.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        Some(format!(
            "{}={token}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}",
            self.session_cookie_name()?
        ))
    }

    /// Configure the accounts with environment variables and create the first admin
    pub fn from_env(
        mut options: AuthOptions,
        database: Connection,
        server_origin: String,
    ) -> Result<Self> {
        options.password_reset = env_flag("PASSWORD_RESET", options.password_reset)?;
        let mailer = Mailer::from_env(options.app_name)?;
        ensure!(
            !mailer.is_enabled() || server_origin.starts_with("http"),
            "SERVER_ORIGIN must be set to the public origin to send mail"
        );
        let auth = Self {
            auth_config: Arc::new(AuthConfig::from_env(
                &server_origin,
                options.oidc_login_cookie,
            )?),
            trusted_proxies: small_http::trusted_proxies_from_env()?.into(),
            rate_limiter: Some(Arc::default()),
            mailer,
            server_origin: server_origin.trim_end_matches('/').to_string(),
            ..Self::new(options, database)
        };
        if env_flag("ADMIN_SEED", true)? {
            auth.seed_admin()?;
        }
        Ok(auth)
    }

    /// Accounts with password login that keep their mails and don't limit logins, for tests
    pub fn new(options: AuthOptions, database: Connection) -> Self {
        Self {
            options,
            server_origin: "*".to_string(),
            database,
            session: None,
            user: None,
            mailer: Mailer::outbox(),
            update_target_user_id: None,
            rate_limiter: None,
            maxminddb_reader: Arc::default(),
            trusted_proxies: Arc::from([]),
            auth_config: Arc::default(),
            oidc_app_logins: Arc::default(),
        }
    }

    /// Create the admin of `ADMIN_EMAIL` and `ADMIN_PASSWORD` in a database without users
    pub fn seed_admin(&self) -> Result<()> {
        if self
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM users", ())?
            != 0
        {
            return Ok(());
        }
        let email =
            std::env::var("ADMIN_EMAIL").unwrap_or_else(|_| "admin@example.com".to_string());
        // Without password login the admin gets no password, it links on OIDC login. Otherwise a
        // random password is generated and logged once
        let password = match std::env::var("ADMIN_PASSWORD") {
            Ok(password) => password_hash(&Zeroizing::new(password)),
            Err(_) if !self.auth_config.password_enabled => UNUSABLE_PASSWORD_HASH.to_string(),
            Err(_) => {
                let password = Zeroizing::new(random_token());
                log::warn!(
                    "Created admin {email} with generated password: {}, change it after logging in",
                    *password
                );
                password_hash(&password)
            }
        };
        self.insert_user(User {
            first_name: "Admin".to_string(),
            last_name: "Admin".to_string(),
            email,
            password,
            role: UserRole::Admin,
            ..Default::default()
        })?;
        log::info!("Admin account created");
        Ok(())
    }

    /// Create the admin and the users of the end-to-end tests, `test@example.com` and
    /// `testadmin@example.com` with the password `password`
    pub fn seed_e2e_users(&self) -> Result<()> {
        self.seed_admin()?;
        for (last_name, email, role) in [
            ("User", "test@example.com", UserRole::Normal),
            ("Admin", "testadmin@example.com", UserRole::Admin),
        ] {
            self.insert_user(User {
                first_name: "Test".to_string(),
                last_name: last_name.to_string(),
                email: email.to_string(),
                password: password_hash("password"),
                role,
                ..Default::default()
            })?;
        }
        Ok(())
    }

    /// Load the DB-IP database at the path that gives sessions their location in the background,
    /// it is downloaded when it is missing
    pub fn load_ip_database(&self, path: String) {
        let reader = self.maxminddb_reader.clone();
        crate::spawn_task("ip-database", move || {
            if let Some(database) = ip_database::load(&path) {
                _ = reader.set(database);
            }
        });
    }

    /// Insert a user
    pub fn insert_user(&self, user: User) -> Result<()> {
        self.database.execute(
            format!(
                "INSERT INTO users ({}) VALUES ({})",
                User::columns(),
                User::values()
            ),
            user,
        )?;
        Ok(())
    }

    /// Insert a session
    pub fn insert_session(&self, session: Session) -> Result<()> {
        self.database.execute(
            format!(
                "INSERT INTO sessions ({}) VALUES ({})",
                Session::columns(),
                Session::values()
            ),
            session,
        )?;
        Ok(())
    }

    /// Mail a user in the background, does nothing when mail isn't set up
    pub fn send_mail(&self, user: &User, subject: &str, body: String) -> Result<()> {
        if !self.mailer.is_enabled() {
            return Ok(());
        }
        self.mailer.send(Mail {
            to: user.email.clone(),
            subject: subject.to_string(),
            body,
        })
    }

    /// The IP address of the client, from the forwarding headers of trusted proxies
    pub fn client_ip(&self, req: &Request) -> String {
        req.ip_from_trusted_proxies(&self.trusted_proxies)
            .to_string()
    }

    /// Whether users can reset their password by mail
    pub(crate) fn password_reset_enabled(&self) -> bool {
        self.options.password_reset && self.auth_config.password_enabled && self.mailer.is_enabled()
    }

    /// Count an attempt for the key, returns `false` when it made too many attempts
    pub fn record_attempt(&self, key: &str) -> bool {
        self.rate_limiter
            .as_ref()
            .is_none_or(|limiter| limiter.hit(key))
    }

    /// The user of the request, fails with a `401 Unauthorized` without one
    pub fn require_user(&self) -> Result<&User, HttpError> {
        self.user.as_ref().ok_or(Status::Unauthorized.into())
    }

    /// The id of the session of the request
    pub(crate) fn session_id(&self) -> Option<Uuid> {
        self.session.as_ref().map(|session| session.id)
    }

    /// Count an attempt of a client IP address, returns `false` when it or its network made too
    /// many attempts, see [`RateLimiter::hit_ip`]
    pub(crate) fn record_ip_attempt(&self, prefix: &str, ip_address: &str) -> bool {
        self.rate_limiter
            .as_ref()
            .is_none_or(|limiter| limiter.hit_ip(prefix, ip_address))
    }

    /// Give back an attempt of a client IP address that succeeded
    pub(crate) fn forgive_ip_attempt(&self, prefix: &str, ip_address: &str) {
        if let Some(limiter) = &self.rate_limiter {
            limiter.forgive_ip(prefix, ip_address);
        }
    }

    pub(crate) fn clear_attempts(&self, key: &str) {
        if let Some(limiter) = &self.rate_limiter {
            limiter.clear(key);
        }
    }
}

// MARK: Utils
fn env_flag(name: &str, default: bool) -> Result<bool> {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .with_context(|| format!("invalid {name}: {value}")),
        Err(_) => Ok(default),
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_seed_admin_password() {
        let seeded_password = |auth: Auth| {
            auth.seed_admin().unwrap();
            auth.database
                .query_some::<String>("SELECT password FROM users", ())
                .unwrap()
        };
        // Without ADMIN_PASSWORD a random password is generated
        let auth = Auth::with_test_database();
        let password = seeded_password(auth);
        assert_ne!(password, UNUSABLE_PASSWORD_HASH);
        assert!(!pbkdf2::password_verify("Password123!", &password).unwrap());

        let auth = Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled: false,
                oidc: None,
            }),
            ..Auth::with_test_database()
        };
        assert_eq!(seeded_password(auth), UNUSABLE_PASSWORD_HASH);
    }
}

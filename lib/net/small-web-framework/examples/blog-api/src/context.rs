/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;

use anyhow::Result;
use bsql::{Connection, run_migrations};
use small_web_framework::auth::{Auth, AuthOptions, HasAuth};

use crate::models::Post;

const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "Blog",
    oidc_login_cookie: None,
    session_cookie: None,
    app_logins: false,
    password_reset: false,
    login_alerts: false,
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
    /// The context of the database in `DATABASE_PATH`
    pub(crate) fn from_env() -> Result<Self> {
        let path = env::var("DATABASE_PATH").unwrap_or_else(|_| "database.db".to_string());
        let database = small_web_framework::open_database(path)?;
        run_migrations!(database, "src/migrations")?;
        Ok(Self {
            auth: Auth::from_env(AUTH_OPTIONS, database.clone(), "*".to_string())?,
            database,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_test_database() -> Result<Self> {
        let database = small_web_framework::open_test_database()?;
        run_migrations!(database, "src/migrations")?;
        Ok(Self {
            auth: Auth::new(AUTH_OPTIONS, database.clone()),
            database,
        })
    }
}

// MARK: Database Helpers
pub(crate) trait DatabaseHelpers {
    fn insert_post(&self, post: Post) -> Result<()>;
}

impl DatabaseHelpers for Connection {
    fn insert_post(&self, post: Post) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO posts ({}) VALUES ({})",
                Post::columns(),
                Post::values()
            ),
            post,
        )?;
        Ok(())
    }
}

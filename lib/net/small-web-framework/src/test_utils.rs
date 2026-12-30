/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;
use std::time::Duration;

use bsql::{Connection, run_migrations};
use jiff::Timestamp;
use small_router::{Router, RouterBuilder};

use crate::consts::SESSION_EXPIRY_SECONDS;
use crate::{
    Auth, AuthOptions, HasAuth, Session, User, UserRole, auth_optional_pre_layer,
    auth_required_pre_layer, guest_routes, hash_token, password_hash, user_routes,
};

impl HasAuth for Auth {
    fn auth(&self) -> &Auth {
        self
    }

    fn auth_mut(&mut self) -> &mut Auth {
        self
    }
}

impl Auth {
    pub(crate) fn with_test_database() -> Self {
        let database = Connection::open_sqlite_memory().expect("Can't create test database");
        database
            .execute_script("PRAGMA foreign_keys = ON")
            .expect("Database error");
        run_migrations!(database, "src/test_migrations").expect("Database error");
        Self::new(
            AuthOptions {
                app_name: "Test",
                oidc_login_cookie: "small_web_framework_oidc_login",
                app_logins: true,
                password_reset: true,
                login_alerts: true,
            },
            database,
        )
    }
}

pub(crate) fn router(ctx: Auth) -> Router<Auth> {
    let router = RouterBuilder::with(ctx).pre_layer(auth_optional_pre_layer);
    let router = guest_routes(router).pre_layer(auth_required_pre_layer);
    user_routes(router).build()
}

pub(crate) static TEST_PASSWORD_HASH: LazyLock<String> =
    LazyLock::new(|| password_hash("password123"));

// Creates a test user and returns (user, token)
pub(crate) fn create_test_user_with_session(ctx: &Auth) -> (User, String) {
    create_test_user_with_session_and_role(ctx, UserRole::Normal)
}

// Creates a test user with specific role and returns (user, token)
pub(crate) fn create_test_user_with_session_and_role(ctx: &Auth, role: UserRole) -> (User, String) {
    // Create test user with specified role
    let user = User {
        first_name: "Test".to_string(),
        last_name: "User".to_string(),
        email: format!("test-{}@example.com", uuid::Uuid::now_v7()),
        password: TEST_PASSWORD_HASH.to_string(),
        role,
        ..Default::default()
    };
    ctx.insert_user(user.clone()).expect("Database error");

    // Create session with token
    let token = format!("test-token-{}", user.id);
    let session = Session {
        user_id: user.id,
        token_hash: hash_token(&token),
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    ctx.insert_session(session).expect("Database error");

    (user, token)
}

pub(crate) fn insert_test_user(ctx: &Auth, first_name: &str, last_name: &str, email: &str) -> User {
    let user = User {
        first_name: first_name.to_string(),
        last_name: last_name.to_string(),
        email: email.to_string(),
        password: TEST_PASSWORD_HASH.to_string(),
        ..Default::default()
    };
    ctx.insert_user(user.clone()).expect("Database error");
    user
}

pub(crate) fn insert_test_session(ctx: &Auth, user_id: uuid::Uuid, token: &str) -> Session {
    let session = Session {
        user_id,
        token_hash: hash_token(token),
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    ctx.insert_session(session.clone()).expect("Database error");
    session
}

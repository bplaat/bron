/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Helpers for the tests of apps, with the `test-utils` feature

use std::sync::LazyLock;
use std::time::Duration;

use jiff::Timestamp;

use crate::auth::consts::SESSION_EXPIRY_SECONDS;
use crate::auth::{HasAuth, Session, User, UserRole, hash_token, password_hash};

/// The password of the test users
pub const TEST_PASSWORD: &str = "password123";

static TEST_PASSWORD_HASH: LazyLock<String> = LazyLock::new(|| password_hash(TEST_PASSWORD));

/// Create a normal test user with a session, returns the user and its session token
pub fn create_test_user_with_session(ctx: &impl HasAuth) -> (User, String) {
    create_test_user_with_session_and_role(ctx, UserRole::Normal)
}

/// Create a test user with a role and a session, returns the user and its session token
pub fn create_test_user_with_session_and_role(
    ctx: &impl HasAuth,
    role: UserRole,
) -> (User, String) {
    let user = User {
        first_name: "Test".to_string(),
        last_name: "User".to_string(),
        email: format!("test-{}@example.com", uuid::Uuid::now_v7()),
        password: TEST_PASSWORD_HASH.to_string(),
        role,
        ..Default::default()
    };
    ctx.auth()
        .insert_user(user.clone())
        .expect("Database error");
    let token = format!("test-token-{}", user.id);
    insert_test_session(ctx, user.id, &token);
    (user, token)
}

/// Create a test user with a name and email
pub fn insert_test_user(
    ctx: &impl HasAuth,
    first_name: &str,
    last_name: &str,
    email: &str,
) -> User {
    let user = User {
        first_name: first_name.to_string(),
        last_name: last_name.to_string(),
        email: email.to_string(),
        password: TEST_PASSWORD_HASH.to_string(),
        ..Default::default()
    };
    ctx.auth()
        .insert_user(user.clone())
        .expect("Database error");
    user
}

/// Create a session with a token for a user
pub fn insert_test_session(ctx: &impl HasAuth, user_id: uuid::Uuid, token: &str) -> Session {
    let session = Session {
        user_id,
        token_hash: hash_token(token),
        expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
        ..Default::default()
    };
    ctx.auth()
        .insert_session(session.clone())
        .expect("Database error");
    session
}

// MARK: Crate tests
#[cfg(test)]
pub(crate) use self::crate_tests::router;

#[cfg(test)]
mod crate_tests {
    use bsql::run_migrations;
    use small_router::{Router, RouterBuilder};

    use crate::RouterBuilderExt;
    use crate::auth::{Auth, AuthOptions};

    impl Auth {
        pub(crate) fn with_test_database() -> Self {
            let database = crate::open_test_database().expect("Can't create test database");
            run_migrations!(database, "src/auth/test_migrations").expect("Database error");
            Self::new(
                AuthOptions {
                    app_name: "Test",
                    oidc_login_cookie: Some("small_web_framework_oidc_login"),
                    session_cookie: Some("small_web_framework_session"),
                    app_logins: true,
                    password_reset: true,
                    login_alerts: true,
                },
                database,
            )
        }
    }

    pub(crate) fn router(ctx: Auth) -> Router<Auth> {
        RouterBuilder::with(ctx)
            .auth_optional()
            .guest_routes()
            .auth_required()
            .user_routes()
            .build()
    }
}

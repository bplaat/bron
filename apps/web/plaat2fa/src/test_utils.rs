/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use jiff::Timestamp;
use small_web_framework::{Session, User, UserRole, hash_token};

use crate::context::{Context, DatabaseHelpers};
use crate::models::Account;

// Creates a test user and returns (user, token)
pub(crate) fn create_test_user_with_session(ctx: &Context) -> (User, String) {
    create_test_user_with_session_and_role(ctx, UserRole::Normal)
}

// Creates a test user with specific role and returns (user, token)
pub(crate) fn create_test_user_with_session_and_role(
    ctx: &Context,
    role: UserRole,
) -> (User, String) {
    // Create test user with specified role
    let user = User {
        first_name: "Test".to_string(),
        last_name: "User".to_string(),
        email: format!("test-{}@example.com", uuid::Uuid::now_v7()),
        role,
        ..Default::default()
    };
    ctx.auth.insert_user(user.clone()).expect("Database error");

    // Create session with token
    let token = format!("test-token-{}", user.id);
    let session = Session {
        user_id: user.id,
        token_hash: hash_token(&token),
        expires_at: Timestamp::now() + Duration::from_secs(3600),
        ..Default::default()
    };
    ctx.auth.insert_session(session).expect("Database error");

    (user, token)
}

pub(crate) fn insert_test_account(ctx: &Context, user_id: uuid::Uuid, service: &str) -> Account {
    let account = Account {
        user_id,
        service: service.to_string(),
        account: "test@example.com".to_string(),
        secret: "JBSWY3DPEHPK3PXP".to_string(),
        ..Default::default()
    };
    ctx.database
        .insert_account(account.clone())
        .expect("Database error");
    account
}

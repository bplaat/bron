/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use small_web_framework::auth::test_utils::{
    create_test_user_with_session, create_test_user_with_session_and_role,
};

use crate::context::{Context, DatabaseHelpers};
use crate::models::Account;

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

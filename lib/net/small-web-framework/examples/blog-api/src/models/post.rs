/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use from_derive::FromStruct;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;

// MARK: Post
#[derive(Clone, FromRow, FromStruct)]
#[from_struct(api::Post, only_into)]
pub(crate) struct Post {
    pub id: Uuid,
    pub user_id: Uuid,
    pub title: String,
    pub body: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Post {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            user_id: Uuid::nil(),
            title: String::new(),
            body: String::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

// MARK: Policies
pub(crate) mod policies {
    use small_web_framework::auth::{User, UserRole};

    use super::*;

    /// Only the writer of a post and admins may change it
    pub(crate) fn can_update(auth_user: &User, post: &Post) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == post.user_id,
        }
    }
}

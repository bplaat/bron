/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_web_framework::auth::{User, UserRole};
use uuid::Uuid;

use crate::api;

#[derive(Clone, FromRow, FromStruct)]
#[from_struct(api::Group, only_into)]
pub(crate) struct Group {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub position: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Group {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            user_id: Uuid::nil(),
            name: String::new(),
            position: 0,
            created_at: now,
            updated_at: now,
        }
    }
}

// MARK: Policies
pub(crate) mod policies {
    use super::*;

    pub(crate) fn can_access(auth_user: &User, group: &Group) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == group.user_id,
        }
    }
}

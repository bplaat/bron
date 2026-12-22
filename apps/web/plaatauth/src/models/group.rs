/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use jiff::Timestamp;
use uuid::Uuid;

use crate::context::Context;

#[derive(Clone, FromRow)]
pub(crate) struct Group {
    pub id: Uuid,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Group {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            name: String::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

// MARK: Validators
pub(crate) mod validators {
    use super::*;

    pub(crate) fn is_unique_name(value: &str, context: &Context) -> validate::Result {
        let count = context
            .database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM groups WHERE name = ? AND id != ?",
                (
                    value.to_string(),
                    context.update_target_id.unwrap_or_else(Uuid::nil),
                ),
            )
            .expect("Database error");
        if count != 0 {
            return Err(validate::Error::new("name is already taken"));
        }
        Ok(())
    }
}

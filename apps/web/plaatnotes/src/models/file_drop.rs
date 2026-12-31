/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use bsql::FromRow;
use jiff::Timestamp;
use small_web_framework::auth::User;
use uuid::Uuid;

use crate::consts::DROP_EXPIRY_DAYS;

// MARK: Drop
/// A file or text that a user sent to a user or one of their devices, the file is stored in
/// `DATA_PATH/drops`
#[derive(Clone, FromRow)]
pub(crate) struct FileDrop {
    pub id: Uuid,
    pub sender_id: Uuid,
    pub sender_device_id: Option<Uuid>,
    pub recipient_id: Uuid,
    pub recipient_device_id: Option<Uuid>,
    pub name: String,
    pub mime_type: String,
    pub size: i64,
    pub text: Option<String>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
}

impl Default for FileDrop {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            sender_id: Uuid::nil(),
            sender_device_id: None,
            recipient_id: Uuid::nil(),
            recipient_device_id: None,
            name: String::new(),
            mime_type: String::new(),
            size: 0,
            text: None,
            expires_at: now + Duration::from_secs(DROP_EXPIRY_DAYS * 24 * 60 * 60),
            created_at: now,
        }
    }
}

// MARK: Policies
pub(crate) mod policies {
    use small_web_framework::auth::UserRole;

    use super::*;

    /// The sender and the recipient can see and delete a drop
    pub(crate) fn can_show(auth_user: &User, drop: &FileDrop) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == drop.sender_id || auth_user.id == drop.recipient_id,
        }
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use small_web_framework::auth::{User, UserRole};
use uuid::Uuid;

use crate::api;

// MARK: Device
/// A browser or app of a user that can receive drops
#[derive(Clone, FromRow)]
pub(crate) struct Device {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub platform: DevicePlatform,
    pub push_token: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Device {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            user_id: Uuid::nil(),
            name: String::new(),
            platform: DevicePlatform::Web,
            push_token: None,
            created_at: now,
            updated_at: now,
        }
    }
}

// The push token stays on the server
impl From<Device> for api::Device {
    fn from(device: Device) -> Self {
        Self {
            id: device.id,
            user_id: device.user_id,
            name: device.name,
            platform: device.platform.into(),
            has_push: device.push_token.is_some(),
            created_at: device.created_at,
            updated_at: device.updated_at,
        }
    }
}

// MARK: DevicePlatform
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::DevicePlatform)]
pub(crate) enum DevicePlatform {
    Web = 0,
    Android = 1,
}

// MARK: Policies
pub(crate) mod policies {
    use super::*;

    pub(crate) fn can_update(auth_user: &User, device: &Device) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == device.user_id,
        }
    }
}

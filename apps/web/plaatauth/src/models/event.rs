/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::Write;

use anyhow::Result;
use bsql::{Connection, FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;

/// An audit log entry
#[derive(Clone, FromRow)]
pub(crate) struct Event {
    pub id: Uuid,
    pub kind: EventKind,
    pub user_id: Option<Uuid>,
    pub app_id: Option<Uuid>,
    pub ip_address: String,
    pub detail: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::EventKind)]
pub(crate) enum EventKind {
    Login = 0,
    LoginFailed = 1,
    MfaFailed = 2,
    Logout = 3,
    PasswordChanged = 4,
    MfaEnabled = 5,
    MfaDisabled = 6,
    RecoveryCodeUsed = 7,
    AppAuthorized = 8,
    AccessDenied = 9,
    TokenReuse = 10,
    EmailVerified = 11,
    AppRevoked = 12,
}

/// Add an entry to the audit log
pub(crate) fn log_event(
    db: &Connection,
    kind: EventKind,
    user_id: Option<Uuid>,
    app_id: Option<Uuid>,
    ip_address: &str,
    detail: Option<String>,
) -> Result<()> {
    if matches!(
        kind,
        EventKind::LoginFailed
            | EventKind::MfaFailed
            | EventKind::AccessDenied
            | EventKind::TokenReuse
    ) {
        let mut message = format!("{kind:?} from {ip_address}");
        if let Some(user_id) = user_id {
            _ = write!(message, " user={user_id}");
        }
        if let Some(app_id) = app_id {
            _ = write!(message, " app={app_id}");
        }
        if let Some(detail) = &detail {
            _ = write!(message, " detail={detail}");
        }
        log::warn!("{message}");
    }
    let event = Event {
        id: Uuid::now_v7(),
        kind,
        user_id,
        app_id,
        ip_address: ip_address.to_string(),
        detail,
        created_at: Timestamp::now(),
    };
    db.execute(
        format!(
            "INSERT INTO events ({}) VALUES ({})",
            Event::columns(),
            Event::values()
        ),
        event,
    )?;
    Ok(())
}

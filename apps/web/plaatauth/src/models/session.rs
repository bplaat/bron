/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;

/// A browser session of the PlaatAuth web app, its creation time is the authentication time
#[derive(Clone, FromRow)]
pub(crate) struct Session {
    pub id: Uuid,
    pub user_id: Uuid,
    pub token_hash: String,
    pub ip_address: String,
    pub client_name: Option<String>,
    pub client_version: Option<String>,
    pub client_os: Option<String>,
    pub mfa: bool,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Session {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            user_id: Uuid::nil(),
            token_hash: String::new(),
            ip_address: String::new(),
            client_name: None,
            client_version: None,
            client_os: None,
            mfa: false,
            expires_at: now,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<Session> for api::Session {
    fn from(session: Session) -> Self {
        Self {
            id: session.id,
            ip_address: session.ip_address,
            client_name: session.client_name,
            client_version: session.client_version,
            client_os: session.client_os,
            mfa: session.mfa,
            expires_at: session.expires_at,
            created_at: session.created_at,
        }
    }
}

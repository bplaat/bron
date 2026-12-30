/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use jiff::Timestamp;
use uuid::Uuid;

use crate::auth::api;
use crate::auth::models::user::{User, UserRole};

/// A login of a user on a device
#[derive(Clone, FromRow)]
pub struct Session {
    /// Unique id
    pub id: Uuid,
    /// Id of the user
    pub user_id: Uuid,
    /// Hash of the token
    pub token_hash: String,
    /// IP address of the login
    pub ip_address: String,
    /// Latitude of the IP address
    pub ip_latitude: Option<f64>,
    /// Longitude of the IP address
    pub ip_longitude: Option<f64>,
    /// Country code of the IP address
    pub ip_country: Option<String>,
    /// City of the IP address
    pub ip_city: Option<String>,
    /// Name of the browser or app
    pub client_name: Option<String>,
    /// Version of the browser or app
    pub client_version: Option<String>,
    /// Operating system
    pub client_os: Option<String>,
    /// Refresh token of the OIDC provider to check the session with
    pub oidc_refresh_token: Option<String>,
    /// When the session was last checked with the OIDC provider
    pub oidc_checked_at: Option<Timestamp>,
    /// When the session expires
    pub expires_at: Timestamp,
    /// When the user logged in
    pub created_at: Timestamp,
    /// When the session was last changed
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
            ip_latitude: None,
            ip_longitude: None,
            ip_country: None,
            ip_city: None,
            client_name: None,
            client_version: None,
            client_os: None,
            oidc_refresh_token: None,
            oidc_checked_at: None,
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
            user_id: session.user_id,
            ip: api::SessionIp {
                address: Some(session.ip_address),
                latitude: session.ip_latitude,
                longitude: session.ip_longitude,
                country: session.ip_country,
                city: session.ip_city,
            },
            client: api::SessionClient {
                name: session.client_name,
                version: session.client_version,
                os: session.client_os,
            },
            expires_at: session.expires_at,
            created_at: session.created_at,
            updated_at: session.updated_at,
        }
    }
}

// MARK: Policies
pub(crate) mod policies {
    use super::*;

    pub(crate) fn can_index(auth_user: &User) -> bool {
        auth_user.role == UserRole::Admin
    }

    pub(crate) fn can_show(auth_user: &User, session: &Session) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == session.user_id,
        }
    }

    pub(crate) fn can_delete(auth_user: &User, session: &Session) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == session.user_id,
        }
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use jiff::Timestamp;
use uuid::Uuid;

/// A one-time code of an OIDC authorization or a forward auth login, only its hash is stored
#[derive(Clone, FromRow)]
pub(crate) struct AuthCode {
    pub id: Uuid,
    pub code_hash: String,
    pub app_id: Uuid,
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub redirect_uri: String,
    pub scope: String,
    pub nonce: Option<String>,
    pub code_challenge: Option<String>,
    pub auth_time: Timestamp,
    pub mfa: bool,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

/// An access or refresh token, only its hash is stored
#[derive(Clone, FromRow)]
pub(crate) struct Token {
    pub id: Uuid,
    pub token_hash: String,
    pub kind: TokenKind,
    pub grant_id: Uuid,
    pub app_id: Uuid,
    pub user_id: Uuid,
    pub scope: String,
    pub auth_time: Timestamp,
    pub mfa: bool,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue)]
pub(crate) enum TokenKind {
    Access = 0,
    Refresh = 1,
}

/// A forward auth session cookie on a protected host
#[derive(Clone, FromRow)]
pub(crate) struct ProxySession {
    pub id: Uuid,
    pub token_hash: String,
    pub app_id: Uuid,
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
}

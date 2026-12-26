/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The bodies of the account routes, keep these the same as in the `openapi.yaml` of the apps

use std::collections::HashMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Report(pub HashMap<String, Vec<String>>);

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Pagination {
    pub page: i64,
    pub limit: i64,
    pub total: i64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct User {
    pub id: Uuid,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub theme: UserTheme,
    pub language: String,
    pub role: UserRole,
    pub oidc_linked: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub id: Uuid,
    pub user_id: Uuid,
    pub ip: SessionIp,
    pub client: SessionClient,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SessionIp {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SessionClient {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
}

#[derive(Copy, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UserTheme {
    System,
    Light,
    Dark,
}

#[derive(Copy, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UserRole {
    Normal,
    Admin,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct LoginBody {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UserCreateBody {
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub role: UserRole,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UserUpdateBody {
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_password: Option<String>,
    pub theme: UserTheme,
    pub language: String,
    pub role: UserRole,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UserChangePasswordBody {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct OidcCallbackBody {
    pub code: String,
    pub state: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OidcAppLoginBody {
    pub code: String,
    pub code_verifier: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthConfigResponse {
    pub password_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_name: Option<String>,
    pub oidc_roles_synced: bool,
    pub password_reset_enabled: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoginResponse {
    pub user_id: Uuid,
    pub token: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OidcCallbackResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_port: Option<u16>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct AuthValidateResponse {
    pub user: User,
    pub session: Session,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct UserIndexResponse {
    pub pagination: Pagination,
    pub data: Vec<User>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SessionIndexResponse {
    pub pagination: Pagination,
    pub data: Vec<Session>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ForgotPasswordBody {
    pub email: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ResetPasswordBody {
    pub token: String,
    pub password: String,
}

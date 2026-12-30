/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use uuid::Uuid;

use crate::auth::{Auth, SYSTEM_LANGUAGE, api};

// MARK: User
/// A user of the app
#[derive(Clone, FromRow)]
pub struct User {
    /// Unique id
    pub id: Uuid,
    /// First name
    pub first_name: String,
    /// Last name
    pub last_name: String,
    /// Email address to log in with
    pub email: String,
    /// Password hash
    pub password: String,
    /// Theme of the web app
    pub theme: UserTheme,
    /// Language of the web app and mails, or `system` for the one of the browser
    pub language: String,
    /// What the user may do
    pub role: UserRole,
    /// Identity at the OIDC provider, when linked
    pub oidc_subject: Option<String>,
    /// When the user was created
    pub created_at: Timestamp,
    /// When the user was last changed
    pub updated_at: Timestamp,
}

impl Default for User {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            first_name: String::new(),
            last_name: String::new(),
            email: String::new(),
            password: String::new(),
            theme: UserTheme::System,
            language: SYSTEM_LANGUAGE.to_string(),
            role: UserRole::Normal,
            oidc_subject: None,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<User> for api::User {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            first_name: user.first_name,
            last_name: user.last_name,
            email: user.email,
            theme: user.theme.into(),
            language: user.language,
            role: user.role.into(),
            oidc_linked: user.oidc_subject.is_some(),
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

// MARK: UserTheme
/// Theme of the web app
#[derive(Copy, Clone, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::UserTheme)]
pub enum UserTheme {
    /// Follow the system
    System = 0,
    /// Always light
    Light = 1,
    /// Always dark
    Dark = 2,
}

// MARK: UserRole
/// What a user may do
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::UserRole)]
pub enum UserRole {
    /// Manages its own account
    Normal = 0,
    /// Manages all users
    Admin = 1,
}

// MARK: Validators
pub(crate) mod validators {
    use super::*;

    pub(crate) fn is_unique_email(value: &str, context: &Auth) -> validate::Result {
        let count = context
            .database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM users WHERE lower(email) = lower(?)",
                value.to_string(),
            )
            .expect("Database error");
        if count != 0 {
            return Err(validate::Error::new("taken"));
        }
        Ok(())
    }

    pub(crate) fn is_unique_email_or_target_user_email(
        value: &str,
        context: &Auth,
    ) -> validate::Result {
        // Allow keeping the same email as the user being updated
        if let Some(target_id) = context.update_target_user_id {
            let count = context
                .database
                .query_some::<i64>(
                    "SELECT COUNT(id) FROM users WHERE lower(email) = lower(?) AND id != ?",
                    (value.to_string(), target_id),
                )
                .expect("Database error");
            if count != 0 {
                return Err(validate::Error::new("taken"));
            }
            return Ok(());
        }
        is_unique_email(value, context)
    }

    /// Validate password complexity: requires at least one uppercase letter, one lowercase letter,
    /// one digit, and one special character (anything that is not alphanumeric).
    pub(crate) fn has_password_complexity(value: &str) -> validate::Result {
        let has_upper = value.chars().any(|c| c.is_ascii_uppercase());
        let has_lower = value.chars().any(|c| c.is_ascii_lowercase());
        let has_digit = value.chars().any(|c| c.is_ascii_digit());
        let has_special = value.chars().any(|c| !c.is_alphanumeric());
        if has_upper && has_lower && has_digit && has_special {
            Ok(())
        } else {
            Err(validate::Error::new("password_weak"))
        }
    }

    // Auth-aware wrapper so complexity can be used on context-validated structs
    pub(crate) fn has_password_complexity_ctx(value: &str, _ctx: &Auth) -> validate::Result {
        has_password_complexity(value)
    }
}

// MARK: Policies
/// What a user may do with other users
pub mod policies {
    use super::*;

    /// Whether the authed user may list all users
    pub fn can_index(auth_user: &User) -> bool {
        auth_user.role == UserRole::Admin
    }

    /// Whether the authed user may create users
    pub fn can_create(auth_user: &User) -> bool {
        auth_user.role == UserRole::Admin
    }

    /// Whether the authed user may see the user and its data
    pub fn can_show(auth_user: &User, user: &User) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == user.id,
        }
    }

    /// Whether the authed user may change the user and its data
    pub fn can_update(auth_user: &User, user: &User) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == user.id,
        }
    }

    /// Whether the authed user may delete the user
    pub fn can_delete(auth_user: &User, user: &User) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == user.id,
        }
    }

    /// Whether the authed user may log in as another user
    pub fn can_login_as(auth_user: &User) -> bool {
        auth_user.role == UserRole::Admin
    }
}

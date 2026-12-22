/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;
use crate::consts::UNUSABLE_PASSWORD_HASH;
use crate::context::Context;

// MARK: User
#[derive(Clone, FromRow)]
pub(crate) struct User {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    pub name: String,
    pub password: String,
    /// Stable `sub` claim, the id for new users, imports keep the subject of their old provider
    pub subject: String,
    pub role: UserRole,
    pub active: bool,
    pub theme: UserTheme,
    pub language: String,
    pub totp_secret: Option<String>,
    pub totp_last_step: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for User {
    fn default() -> Self {
        let now = Timestamp::now();
        let id = Uuid::now_v7();
        Self {
            id,
            username: String::new(),
            email: String::new(),
            email_verified_at: None,
            name: String::new(),
            password: UNUSABLE_PASSWORD_HASH.to_string(),
            subject: id.to_string(),
            role: UserRole::Normal,
            active: true,
            theme: UserTheme::System,
            language: "en".to_string(),
            totp_secret: None,
            totp_last_step: None,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<User> for api::User {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            email: user.email,
            email_verified: user.email_verified_at.is_some(),
            name: user.name,
            subject: user.subject,
            role: user.role.into(),
            active: user.active,
            theme: user.theme.into(),
            language: user.language,
            mfa_enabled: user.totp_secret.is_some(),
            has_password: user.password != UNUSABLE_PASSWORD_HASH,
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

// MARK: UserTheme
#[derive(Copy, Clone, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::UserTheme)]
pub(crate) enum UserTheme {
    System = 0,
    Light = 1,
    Dark = 2,
}

// MARK: UserRole
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::UserRole)]
pub(crate) enum UserRole {
    Normal = 0,
    Admin = 1,
}

// MARK: Validators
pub(crate) mod validators {
    use super::*;

    fn is_unique(column: &str, value: &str, context: &Context) -> validate::Result {
        // Allow keeping the value of the user being updated
        let count = context
            .database
            .query_some::<i64>(
                // Logins match usernames and emails, so neither may equal one of another user
                "SELECT COUNT(id) FROM users WHERE (username = ?1 OR email = ?1) AND id != ?2",
                (
                    value.to_string(),
                    context.update_target_id.unwrap_or_else(Uuid::nil),
                ),
            )
            .expect("Database error");
        if count != 0 {
            return Err(validate::Error::new(format!("{column} is already taken")));
        }
        Ok(())
    }

    pub(crate) fn is_unique_email(value: &str, context: &Context) -> validate::Result {
        is_unique("email", value, context)
    }

    pub(crate) fn is_unique_username(value: &str, context: &Context) -> validate::Result {
        is_unique("username", value, context)
    }

    pub(crate) fn is_username(value: &str, _: &Context) -> validate::Result {
        if value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._@-".contains(&byte))
        {
            Ok(())
        } else {
            Err(validate::Error::new(
                "Can only contain letters, digits and . _ @ -",
            ))
        }
    }

    pub(crate) fn is_language(value: &str, _: &Context) -> validate::Result {
        if ["en", "nl"].contains(&value) {
            Ok(())
        } else {
            Err(validate::Error::new("Unsupported language"))
        }
    }

    /// Password complexity: an uppercase and lowercase letter, a digit and a special character
    pub(crate) fn has_password_complexity(value: &str) -> validate::Result {
        let has_upper = value.chars().any(|c| c.is_uppercase());
        let has_lower = value.chars().any(|c| c.is_lowercase());
        let has_digit = value.chars().any(|c| c.is_ascii_digit());
        let has_special = value.chars().any(|c| !c.is_alphanumeric());
        if has_upper && has_lower && has_digit && has_special {
            Ok(())
        } else {
            Err(validate::Error::new(
                "Must contain at least one uppercase letter, one lowercase letter, one digit, and one special character",
            ))
        }
    }

    pub(crate) fn has_password_complexity_ctx(value: &str, _: &Context) -> validate::Result {
        has_password_complexity(value)
    }
}

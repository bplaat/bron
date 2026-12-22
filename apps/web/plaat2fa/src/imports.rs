/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Context as _, Result};
use uuid::Uuid;

use crate::api;
use crate::context::{Context, DatabaseHelpers};
use crate::models::Account;

/// Import the accounts of a backup file for the user with the email, returns the number of accounts
pub(crate) fn run(path: &str, email: &str, ctx: &Context) -> Result<usize> {
    let content = std::fs::read_to_string(path).with_context(|| format!("Can't read {path}"))?;
    let user_id = ctx
        .database
        .query::<Uuid>("SELECT id FROM users WHERE email = ?", email.to_string())?
        .next()
        .transpose()?
        .with_context(|| format!("No user with email {email}"))?;
    let (_, accounts) = parse(&content)?;
    ctx.database.append_accounts(user_id, accounts)
}

/// Detect the format of a backup and parse its accounts, without user, group and position
pub(crate) fn parse(content: &str) -> Result<(api::ImportFormat, Vec<Account>)> {
    let (format, accounts) = plaat2fa_shared::parse_import(content)?;
    let format = match format {
        plaat2fa_shared::ImportFormat::Twofauth => api::ImportFormat::Twofauth,
        plaat2fa_shared::ImportFormat::GoogleAuthenticator => {
            api::ImportFormat::GoogleAuthenticator
        }
        plaat2fa_shared::ImportFormat::Otpauth => api::ImportFormat::Otpauth,
    };
    Ok((format, accounts.into_iter().map(Account::from).collect()))
}

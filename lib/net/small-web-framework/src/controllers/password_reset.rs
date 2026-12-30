/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::controllers::users::revoke_user_sessions;
use crate::controllers::{field_error, parse_body};
use crate::models::user::User;
use crate::models::user::validators::has_password_complexity;
use crate::password::{UNUSABLE_PASSWORD_HASH, password_hash};
use crate::{Auth, api, ip_network, mails, password_reset};

// MARK: Handlers
#[derive(Validate, FromStruct)]
#[from_struct(api::ForgotPasswordBody, only_from)]
struct ForgotPasswordBody {
    #[validate(email)]
    email: String,
}

/// Mail a reset link, the response never tells whether the account exists
pub(crate) fn auth_forgot_password(req: &Request, ctx: &Auth) -> Result<Response> {
    if !ctx.password_reset_enabled() {
        return Ok(Response::with_status(Status::Forbidden));
    }
    let body = parse_body!(req, api::ForgotPasswordBody, ForgotPasswordBody);
    if !ctx.record_attempt(&format!(
        "password-reset:{}",
        ip_network(&ctx.client_ip(req))
    )) {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    let user = ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE lower(email) = lower(?1) ORDER BY email = ?1 DESC LIMIT 1",
                User::columns()
            ),
            body.email,
        )?
        .next()
        .transpose()?;
    // Users without a password log in with OIDC, a mail must not give them a second way in
    if let Some(user) = user.filter(|user| user.password != UNUSABLE_PASSWORD_HASH)
        && let Some(token) = password_reset::create(&ctx.database, user.id)?
    {
        mails::send_password_reset(req, ctx, &user, &token)?;
    }
    Ok(Response::with_status(Status::NoContent))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::ResetPasswordBody, only_from)]
struct ResetPasswordBody {
    #[validate(length(min = 1, max = 128))]
    token: String,
    #[validate(ascii, length(min = 8, max = 128), custom(has_password_complexity))]
    password: Zeroizing<String>,
}

/// Set a new password with the token of a reset link
pub(crate) fn auth_reset_password(req: &Request, ctx: &Auth) -> Result<Response> {
    if !ctx.password_reset_enabled() {
        return Ok(Response::with_status(Status::Forbidden));
    }
    let body = parse_body!(req, api::ResetPasswordBody, ResetPasswordBody);
    let invalid = || field_error("token", "link_invalid");

    // Check the token before hashing, so requests without a valid one stay cheap
    if password_reset::find(&ctx.database, &body.token)?.is_none() {
        return Ok(invalid());
    }
    let password = password_hash(&body.password);
    let user_id = ctx.database.transaction(|db| -> Result<Option<Uuid>> {
        // Only one request can use the token
        let Some(user_id) = password_reset::find(db, &body.token)? else {
            return Ok(None);
        };
        db.execute(
            "UPDATE users SET password = ?, updated_at = ? WHERE id = ?",
            (password.clone(), Timestamp::now(), user_id),
        )?;
        password_reset::revoke(db, user_id)?;
        revoke_user_sessions(db, user_id, None)?;
        Ok(Some(user_id))
    })?;
    Ok(match user_id {
        Some(user_id) => {
            log::info!("Password of user {user_id} reset by mail");
            Response::with_status(Status::NoContent)
        }
        None => invalid(),
    })
}

// MARK: Tests
#[cfg(test)]
mod test;

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use from_derive::FromStruct;
use jiff::Timestamp;
use small_web_framework::auth::resolve_language;
use small_web_framework::mail::Mail;
use small_web_framework::prelude::*;
use small_web_framework::{RequestExt, field_error};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::api;
use crate::consts::{EMAIL_VERIFICATION_EXPIRY_SECONDS, EMAIL_VERIFICATION_RESEND_SECONDS};
use crate::context::Context;
use crate::controllers::{client_ip, path_id, revoke_user_access};
use crate::crypto::{hash_token, password_hash, password_verify, random_token};
use crate::mfa::{new_totp_secret, replace_recovery_codes, totp_uri, verify_totp};
use crate::models::event::log_event;
use crate::models::user::validators;
use crate::models::{EventKind, Session, User, UserTheme};
use crate::rate_limit::password_key;

// MARK: Profile
#[derive(Validate, FromStruct)]
#[validate(context(Context))]
#[from_struct(api::AccountUpdateBody, only_from)]
struct AccountUpdateBody {
    #[validate(length(min = 1, max = 128))]
    name: String,
    #[validate(email, length(max = 255), custom(validators::is_unique))]
    email: String,
    theme: api::UserTheme,
    #[validate(custom(validators::is_language))]
    language: String,
    #[validate(length(max = 128))]
    current_password: Option<Zeroizing<String>>,
}

pub(crate) fn account_update(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let mut validate_ctx = ctx.clone();
    validate_ctx.update_target_id = Some(user.id);
    let body: AccountUpdateBody =
        req.validated_body_with::<api::AccountUpdateBody, _>(&validate_ctx)?;

    // A new address only replaces the current one once the link mailed to it is opened, so
    // apps never get an address the user doesn't own
    let email_changed = !body.email.eq_ignore_ascii_case(&user.email);
    if email_changed {
        if !ctx.mailer.is_enabled() {
            return Err(field_error("email", "email_admin_only").into());
        }
        if verification_sent_recently(ctx, user.id)? {
            return Err(field_error("email", "email_rate_limited").into());
        }
        // A new email can reset the password, so a stolen session alone must not change it
        let password = body
            .current_password
            .as_ref()
            .map_or("", |password| password.as_str());
        check_password(ctx, user, password, "current_password")?;
    }

    let updated = User {
        name: body.name,
        theme: UserTheme::from(body.theme),
        language: body.language,
        updated_at: Timestamp::now(),
        ..user.clone()
    };
    ctx.database.execute(
        "UPDATE users SET name = ?, theme = ?, language = ?, updated_at = ? WHERE id = ?",
        (
            updated.name.clone(),
            updated.theme,
            updated.language.clone(),
            updated.updated_at,
            updated.id,
        ),
    )?;
    if email_changed {
        send_verification_mail(req, ctx, &updated, &body.email)?;
    }
    Ok(Response::with_json(api::User::from(updated)))
}

// MARK: Email verification
/// Drop the open verification links of a user and, when the address isn't verified, mail a new
/// one when mail is set up
pub(crate) fn restart_email_verification(req: &Request, ctx: &Context, user: &User) -> Result<()> {
    if user.email_verified_at.is_none() && ctx.mailer.is_enabled() {
        send_verification_mail(req, ctx, user, &user.email)
    } else {
        ctx.database
            .execute("DELETE FROM email_verifications WHERE user_id = ?", user.id)?;
        Ok(())
    }
}

fn verification_sent_recently(ctx: &Context, user_id: Uuid) -> Result<bool> {
    let last_sent = ctx
        .database
        .query_first::<Timestamp>(
            "SELECT created_at FROM email_verifications WHERE user_id = ? ORDER BY created_at DESC LIMIT 1",
            user_id,
        )?;
    Ok(last_sent.is_some_and(|sent| {
        Timestamp::now().as_second() - sent.as_second() < EMAIL_VERIFICATION_RESEND_SECONDS
    }))
}

/// Mail a link that verifies an address for the user, replacing earlier links. Opening it
/// verifies the current address or changes to the new one
fn send_verification_mail(req: &Request, ctx: &Context, user: &User, email: &str) -> Result<()> {
    ctx.database
        .execute("DELETE FROM email_verifications WHERE user_id = ?", user.id)?;
    let token = random_token();
    let now = Timestamp::now();
    ctx.database.execute(
        "INSERT INTO email_verifications (id, user_id, email, token_hash, expires_at, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        (
            Uuid::now_v7(),
            user.id,
            email.to_string(),
            hash_token(&token),
            now + Duration::from_secs(EMAIL_VERIFICATION_EXPIRY_SECONDS),
            now,
        ),
    )?;
    // The token is in the fragment, so it never reaches server logs or other sites
    let link = format!("{}/verify-email#{token}", ctx.server_origin);
    let (subject, body) = if resolve_language(&user.language, req.headers.get("Accept-Language"))
        == "nl"
    {
        (
            "Bevestig je e-mailadres",
            format!(
                "Hoi {},\n\nOpen deze link om dit e-mailadres voor je PlaatAuth account te bevestigen:\n\n{link}\n\nDe link is 24 uur geldig. Heb je hier niet om gevraagd? Dan kun je deze e-mail negeren.\n",
                user.name
            ),
        )
    } else {
        (
            "Verify your email address",
            format!(
                "Hi {},\n\nOpen this link to verify this email address for your PlaatAuth account:\n\n{link}\n\nThe link is valid for 24 hours. If you didn't ask for this, you can ignore this email.\n",
                user.name
            ),
        )
    };
    ctx.mailer.send(Mail {
        to: email.to_string(),
        subject: subject.to_string(),
        body,
    })
}

pub(crate) fn account_verify_email(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    if user.email_verified_at.is_some() {
        return Ok(Response::with_status(Status::Conflict));
    }
    if !ctx.mailer.is_enabled() {
        return Ok(Response::with_status(Status::ServiceUnavailable));
    }
    if verification_sent_recently(ctx, user.id)? {
        return Ok(Response::with_status(Status::TooManyRequests));
    }
    send_verification_mail(req, ctx, user, &user.email)?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Password
/// Check the password of the signed in user, limited like logins so a stolen session can't
/// guess it
fn check_password(
    ctx: &Context,
    user: &User,
    password: &str,
    field: &str,
) -> Result<(), HttpError> {
    let key = password_key(user.id);
    if !ctx.rate_limiter.hit(&key) {
        return Err(Status::TooManyRequests.into());
    }
    if !password_verify(password, &user.password) {
        return Err(field_error(field, "password_incorrect"));
    }
    ctx.rate_limiter.clear(&key);
    Ok(())
}

#[derive(Validate, FromStruct)]
#[from_struct(api::ChangePasswordBody, only_from)]
struct ChangePasswordBody {
    #[validate(length(min = 1, max = 128))]
    current_password: Zeroizing<String>,
    #[validate(
        length(min = 8, max = 128),
        custom(validators::has_password_complexity)
    )]
    new_password: Zeroizing<String>,
}

pub(crate) fn account_change_password(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, session) = ctx.require_auth()?;
    let body: ChangePasswordBody = req.validated_body::<api::ChangePasswordBody, _>()?;
    check_password(ctx, user, &body.current_password, "current_password")?;

    ctx.database.execute(
        "UPDATE users SET password = ?, updated_at = ? WHERE id = ?",
        (password_hash(&body.new_password), Timestamp::now(), user.id),
    )?;
    // Somebody who knew the old password must lose access
    revoke_user_access(&ctx.database, user.id, Some(session.id))?;
    log_event(
        &ctx.database,
        EventKind::PasswordChanged,
        Some(user.id),
        None,
        &client_ip(req, ctx),
        None,
    )?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: MFA
#[derive(Validate, FromStruct)]
#[from_struct(api::PasswordBody, only_from)]
struct PasswordBody {
    #[validate(length(min = 1, max = 128))]
    password: Zeroizing<String>,
}

/// Start TOTP setup, the password is asked so a stolen session can't lock the user out with MFA
pub(crate) fn account_mfa_setup(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    if user.totp_secret.is_some() {
        return Ok(Response::with_status(Status::Conflict));
    }
    let body: PasswordBody = req.validated_body::<api::PasswordBody, _>()?;
    check_password(ctx, user, &body.password, "password")?;
    let secret = new_totp_secret();
    ctx.totp_setups.insert(user.id, secret.clone());
    Ok(Response::with_json(api::MfaSetupResponse {
        uri: totp_uri("PlaatAuth", &user.username, &secret),
        secret,
    }))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::MfaEnableBody, only_from)]
struct MfaEnableBody {
    #[validate(length(min = 6, max = 6))]
    code: String,
}

pub(crate) fn account_mfa_enable(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let body: MfaEnableBody = req.validated_body::<api::MfaEnableBody, _>()?;
    if user.totp_secret.is_some() {
        return Ok(Response::with_status(Status::Conflict));
    }
    let Some(secret) = ctx.totp_setups.get(user.id) else {
        return Err(field_error("code", "mfa_setup_expired").into());
    };
    let now = Timestamp::now().as_second() as u64;
    let Some(step) = verify_totp(&secret, &body.code, None, now) else {
        return Err(field_error("code", "code_invalid").into());
    };

    ctx.database.execute(
        "UPDATE users SET totp_secret = ?, totp_last_step = ?, updated_at = ? WHERE id = ?",
        (secret, step, Timestamp::now(), user.id),
    )?;
    ctx.totp_setups.remove(user.id);
    let codes = replace_recovery_codes(&ctx.database, user.id)?;
    log_event(
        &ctx.database,
        EventKind::MfaEnabled,
        Some(user.id),
        None,
        &client_ip(req, ctx),
        None,
    )?;
    Ok(Response::with_json(api::RecoveryCodesResponse { codes }))
}

pub(crate) fn account_mfa_disable(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let body: PasswordBody = req.validated_body::<api::PasswordBody, _>()?;
    check_password(ctx, user, &body.password, "password")?;
    disable_mfa(ctx, user.id)?;
    log_event(
        &ctx.database,
        EventKind::MfaDisabled,
        Some(user.id),
        None,
        &client_ip(req, ctx),
        None,
    )?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn disable_mfa(ctx: &Context, user_id: Uuid) -> Result<()> {
    ctx.database.execute(
        "UPDATE users SET totp_secret = NULL, totp_last_step = NULL, updated_at = ? WHERE id = ?",
        (Timestamp::now(), user_id),
    )?;
    ctx.database
        .execute("DELETE FROM recovery_codes WHERE user_id = ?", user_id)?;
    Ok(())
}

pub(crate) fn account_mfa_recovery_codes(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let body: PasswordBody = req.validated_body::<api::PasswordBody, _>()?;
    if user.totp_secret.is_none() {
        return Ok(Response::with_status(Status::Conflict));
    }
    check_password(ctx, user, &body.password, "password")?;
    let codes = replace_recovery_codes(&ctx.database, user.id)?;
    Ok(Response::with_json(api::RecoveryCodesResponse { codes }))
}

// MARK: Sessions
pub(crate) fn account_sessions(_: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let sessions = ctx
        .database
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE user_id = ? AND expires_at > ? ORDER BY created_at DESC",
                Session::columns()
            ),
            (user.id, Timestamp::now()),
        )?
        .map(|session| session.map(api::Session::from))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(sessions))
}

pub(crate) fn account_sessions_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let (user, _) = ctx.require_auth()?;
    let session_id = path_id(req, "session_id")?;
    let result = ctx.database.execute(
        "DELETE FROM sessions WHERE id = ? AND user_id = ?",
        (session_id, user.id),
    )?;
    if result.affected_rows == 0 {
        return Ok(Response::with_status(Status::NotFound));
    }
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::router;
    use crate::test_utils::*;

    #[test]
    fn test_update_profile_and_unique_email() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_user(&ctx, "taken");

        let body = |email: &str| serde_json::json!({ "name": "New Name", "email": email, "theme": "dark", "language": "nl" });
        let res = router.handle(&api_request(
            "PUT",
            "/api/account",
            &token,
            body(&user.email),
        ));
        assert_eq!(res.status, Status::Ok);
        let updated = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(updated.name, "New Name");
        assert_eq!(updated.language, "nl");

        let res = router.handle(&api_request(
            "PUT",
            "/api/account",
            &token,
            body("taken@example.com"),
        ));
        assert_eq!(res.status, Status::BadRequest);
        let res = router.handle(&api_request(
            "PUT",
            "/api/account",
            &token,
            body(&"a".repeat(300)),
        ));
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_email_verification() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let send = || {
            router
                .handle(&api_request(
                    "POST",
                    "/api/account/verify-email",
                    &token,
                    serde_json::Value::Null,
                ))
                .status
        };
        let verify = |token: &str| {
            router
                .handle(
                    &Request::post("http://localhost/api/auth/verify-email")
                        .header("X-Requested-With", "PlaatAuth")
                        .header("Content-Type", "application/json")
                        .body(serde_json::json!({ "token": token }).to_string()),
                )
                .status
        };
        let last_link_token = || {
            let mail = ctx.mailer.sent().pop().unwrap();
            let (_, token) = mail.body.split_once("/verify-email#").unwrap();
            token.split_whitespace().next().unwrap().to_string()
        };
        let is_verified = || {
            ctx.database
                .query_some::<bool>(
                    "SELECT email_verified_at IS NOT NULL FROM users WHERE id = ?",
                    user.id,
                )
                .unwrap()
        };

        let change_email = |email: &str| {
            router.handle(&api_request(
                "PUT",
                "/api/account",
                &token,
                serde_json::json!({ "name": "Name", "email": email, "theme": "system", "language": "en", "currentPassword": TEST_PASSWORD }),
            ))
        };
        let allow_resend = || {
            ctx.database
                .execute(
                    "UPDATE email_verifications SET created_at = ? WHERE user_id = ?",
                    (Timestamp::now() - Duration::from_secs(120), user.id),
                )
                .unwrap();
        };
        let current_email = || {
            ctx.database
                .query_some::<String>("SELECT email FROM users WHERE id = ?", user.id)
                .unwrap()
        };

        // A second mail within a minute is refused, also for an email change
        assert_eq!(send(), Status::NoContent);
        assert_eq!(send(), Status::TooManyRequests);
        assert_eq!(ctx.mailer.sent()[0].to, user.email);
        assert_eq!(change_email("new@example.com").status, Status::BadRequest);

        // A new address only replaces the current one once its link is opened
        let old_link = last_link_token();
        allow_resend();
        let res = change_email("new@example.com");
        assert_eq!(res.status, Status::Ok);
        let updated = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(updated.email, user.email);
        assert_eq!(ctx.mailer.sent().last().unwrap().to, "new@example.com");
        assert_eq!(verify(&old_link), Status::BadRequest);
        let new_link = last_link_token();
        assert_eq!(verify(&new_link), Status::NoContent);
        assert_eq!(current_email(), "new@example.com");
        assert!(is_verified());
        assert_eq!(verify(&new_link), Status::BadRequest);
        assert_eq!(send(), Status::Conflict);

        // An address can't be the username of another user, logins match both
        insert_test_user(&ctx, "carol@example.com");
        assert_eq!(change_email("carol@example.com").status, Status::BadRequest);

        // An address another user took since the link was sent stays theirs
        allow_resend();
        assert_eq!(change_email("later@example.com").status, Status::Ok);
        let link = last_link_token();
        let other = insert_test_user(&ctx, "dave");
        ctx.database
            .execute(
                "UPDATE users SET email = 'later@example.com' WHERE id = ?",
                other.id,
            )
            .unwrap();
        assert_eq!(verify(&link), Status::BadRequest);
        assert_eq!(current_email(), "new@example.com");

        // A stolen session can't change the email without the password
        allow_resend();
        let mails = ctx.mailer.sent().len();
        for body in [
            serde_json::json!({ "name": "Name", "email": "evil@example.com", "theme": "system", "language": "en" }),
            serde_json::json!({ "name": "Name", "email": "evil@example.com", "theme": "system", "language": "en", "currentPassword": "wrong" }),
        ] {
            let res = router.handle(&api_request("PUT", "/api/account", &token, body));
            assert_eq!(res.status, Status::BadRequest);
        }
        assert_eq!(ctx.mailer.sent().len(), mails);

        // A pending change ends with the password it was asked with
        assert_eq!(change_email("evil@example.com").status, Status::Ok);
        let link = last_link_token();
        let res = router.handle(&api_request(
            "POST",
            "/api/account/change-password",
            &token,
            serde_json::json!({ "currentPassword": TEST_PASSWORD, "newPassword": "NewPassword1!" }),
        ));
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(verify(&link), Status::BadRequest);
        assert_eq!(current_email(), "new@example.com");
    }

    #[test]
    fn test_change_password_revokes_other_sessions() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let other = insert_test_session(&ctx, user.id);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/change-password",
            &token,
            serde_json::json!({ "currentPassword": "wrong", "newPassword": "NewPassword1!" }),
        ));
        assert_eq!(res.status, Status::BadRequest);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/change-password",
            &token,
            serde_json::json!({ "currentPassword": TEST_PASSWORD, "newPassword": "weak" }),
        ));
        assert_eq!(res.status, Status::BadRequest);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/change-password",
            &token,
            serde_json::json!({ "currentPassword": TEST_PASSWORD, "newPassword": "NewPassword1!" }),
        ));
        assert_eq!(res.status, Status::NoContent);
        let session_ok = |token: &str| {
            router
                .handle(
                    &Request::get("http://localhost/api/auth/session")
                        .header("Cookie", session_cookie(token)),
                )
                .status
        };
        assert_eq!(session_ok(&token), Status::Ok);
        assert_eq!(session_ok(&other), Status::Unauthorized);
    }

    #[test]
    fn test_enable_and_disable_mfa() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/enable",
            &token,
            serde_json::json!({ "code": "123456" }),
        ));
        assert_eq!(res.status, Status::BadRequest);

        // Setup needs the password
        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/setup",
            &token,
            serde_json::json!({ "password": "wrong" }),
        ));
        assert_eq!(res.status, Status::BadRequest);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/setup",
            &token,
            serde_json::json!({ "password": TEST_PASSWORD }),
        ));
        assert_eq!(res.status, Status::Ok);
        let setup = serde_json::from_slice::<api::MfaSetupResponse>(&res.body).unwrap();
        assert!(setup.uri.starts_with("otpauth://totp/"));

        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/enable",
            &token,
            serde_json::json!({ "code": "000000" }),
        ));
        assert_eq!(res.status, Status::BadRequest);
        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/enable",
            &token,
            serde_json::json!({ "code": current_totp_code(&setup.secret) }),
        ));
        assert_eq!(res.status, Status::Ok);
        let codes = serde_json::from_slice::<api::RecoveryCodesResponse>(&res.body).unwrap();
        assert_eq!(codes.codes.len(), crate::consts::RECOVERY_CODE_COUNT);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/setup",
            &token,
            serde_json::json!({ "password": TEST_PASSWORD }),
        ));
        assert_eq!(res.status, Status::Conflict);

        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/disable",
            &token,
            serde_json::json!({ "password": "wrong" }),
        ));
        assert_eq!(res.status, Status::BadRequest);
        let res = router.handle(&api_request(
            "POST",
            "/api/account/mfa/disable",
            &token,
            serde_json::json!({ "password": TEST_PASSWORD }),
        ));
        assert_eq!(res.status, Status::NoContent);
    }

    #[test]
    fn test_sessions_only_own() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let (other_user, _) = create_test_user_with_session(&ctx);
        let other_session = ctx
            .database
            .query_some::<Uuid>("SELECT id FROM sessions WHERE user_id = ?", other_user.id)
            .unwrap();

        let res = router.handle(
            &Request::get("http://localhost/api/account/sessions")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(
            serde_json::from_slice::<Vec<api::Session>>(&res.body)
                .unwrap()
                .len(),
            1
        );

        let res = router.handle(&api_request(
            "DELETE",
            &format!("/api/account/sessions/{other_session}"),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::NotFound);
    }
}

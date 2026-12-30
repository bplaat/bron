/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use small_web_framework::auth::{password_reset, resolve_language};
use small_web_framework::mail::Mail;
use small_web_framework::{RequestExt, field_error};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::api;
use crate::context::Context;
use crate::controllers::{client_ip, revoke_user_access};
use crate::crypto::password_hash;
use crate::models::event::log_event;
use crate::models::user::validators;
use crate::models::{EventKind, User};
use crate::rate_limit::password_reset_key;

// MARK: Handlers
#[derive(Validate, FromStruct)]
#[from_struct(api::ForgotPasswordBody, only_from)]
struct ForgotPasswordBody {
    #[validate(length(min = 1, max = 255))]
    login: String,
}

/// Mail a reset link, the response never tells whether the account exists
pub(crate) fn auth_forgot_password(req: &Request, ctx: &Context) -> Result<Response> {
    if !ctx.mailer.is_enabled() {
        return Ok(Response::with_status(Status::ServiceUnavailable));
    }
    let body: ForgotPasswordBody = req.validated_body::<api::ForgotPasswordBody, _>()?;
    if !ctx
        .rate_limiter
        .hit(&password_reset_key(&client_ip(req, ctx)))
    {
        return Ok(Response::with_status(Status::TooManyRequests));
    }

    // Only a verified address is known to belong to the user
    let user = ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE (username = ?1 OR email = ?1) AND active = 1 AND email_verified_at IS NOT NULL LIMIT 1",
                User::columns()
            ),
            body.login,
        )?
        .next()
        .transpose()?;
    if let Some(user) = user
        && let Some(token) = password_reset::create(&ctx.database, user.id)?
    {
        send_reset_mail(req, ctx, &user, &token)?;
    }
    Ok(Response::with_status(Status::NoContent))
}

fn send_reset_mail(req: &Request, ctx: &Context, user: &User, token: &str) -> Result<()> {
    // The token is in the fragment, so it never reaches server logs or other sites
    let link = format!("{}/reset-password#{token}", ctx.server_origin);
    let (subject, body) = if resolve_language(&user.language, req.headers.get("Accept-Language"))
        == "nl"
    {
        (
            "Stel een nieuw wachtwoord in",
            format!(
                "Hoi {},\n\nOpen deze link om een nieuw wachtwoord voor je PlaatAuth account in te stellen:\n\n{link}\n\nDe link is 1 uur geldig en werkt één keer. Heb je hier niet om gevraagd? Dan kun je deze e-mail negeren.\n",
                user.name
            ),
        )
    } else {
        (
            "Reset your password",
            format!(
                "Hi {},\n\nOpen this link to set a new password for your PlaatAuth account:\n\n{link}\n\nThe link is valid for 1 hour and works once. If you didn't ask for this, you can ignore this email.\n",
                user.name
            ),
        )
    };
    ctx.mailer.send(Mail {
        to: user.email.clone(),
        subject: subject.to_string(),
        body,
    })
}

#[derive(Validate, FromStruct)]
#[from_struct(api::ResetPasswordBody, only_from)]
struct ResetPasswordBody {
    #[validate(length(min = 1, max = 128))]
    token: String,
    #[validate(
        length(min = 8, max = 128),
        custom(validators::has_password_complexity)
    )]
    password: Zeroizing<String>,
}

/// Set a new password with the token of a reset link, a second factor is still needed to log in
pub(crate) fn auth_reset_password(req: &Request, ctx: &Context) -> Result<Response> {
    let body: ResetPasswordBody = req.validated_body::<api::ResetPasswordBody, _>()?;
    let invalid = || Response::from(field_error("token", "link_invalid"));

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
        // Somebody who knew the old password must lose access, this also revokes the links
        revoke_user_access(db, user_id, None)?;
        log_event(
            db,
            EventKind::PasswordChanged,
            Some(user_id),
            None,
            &client_ip(req, ctx),
            Some("by reset link".to_string()),
        )?;
        Ok(Some(user_id))
    })?;
    Ok(if user_id.is_some() {
        Response::with_status(Status::NoContent)
    } else {
        invalid()
    })
}

// MARK: Tests
#[cfg(test)]
mod test {
    use small_router::Router;
    use small_web_framework::auth::RateLimiter;
    use small_web_framework::mail::Mailer;

    use super::*;
    use crate::crypto::password_verify;
    use crate::layers::CSRF_HEADER;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, session_cookie};

    fn post(router: &Router<Context>, path: &str, body: serde_json::Value) -> Status {
        router
            .handle(
                &Request::post(format!("http://localhost/api/auth/{path}"))
                    .header(CSRF_HEADER.0, CSRF_HEADER.1)
                    .header("Content-Type", "application/json")
                    .body(body.to_string()),
            )
            .status
    }

    fn forgot(router: &Router<Context>, login: &str) -> Status {
        post(
            router,
            "forgot-password",
            serde_json::json!({ "login": login }),
        )
    }

    fn reset(router: &Router<Context>, token: &str, password: &str) -> Status {
        post(
            router,
            "reset-password",
            serde_json::json!({ "token": token, "password": password }),
        )
    }

    fn verify_email(ctx: &Context, user: &User) {
        ctx.database
            .execute(
                "UPDATE users SET email_verified_at = ? WHERE id = ?",
                (Timestamp::now(), user.id),
            )
            .unwrap();
    }

    fn mailed_token(ctx: &Context) -> String {
        let mail = ctx.mailer.sent().pop().unwrap();
        let (_, token) = mail.body.split_once("/reset-password#").unwrap();
        token.split_whitespace().next().unwrap().to_string()
    }

    #[test]
    fn test_reset_password() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        verify_email(&ctx, &user);

        assert_eq!(forgot(&router, &user.username), Status::NoContent);
        assert_eq!(ctx.mailer.sent()[0].to, user.email);
        let link = mailed_token(&ctx);

        // A rejected password doesn't use up the link
        assert_eq!(reset(&router, &link, "weak"), Status::BadRequest);
        assert_eq!(reset(&router, &link, "NewP@ssw0rd!"), Status::NoContent);
        assert_eq!(reset(&router, &link, "OtherP@ss1!"), Status::BadRequest);

        let hash = ctx
            .database
            .query_some::<String>("SELECT password FROM users WHERE id = ?", user.id)
            .unwrap();
        assert!(password_verify("NewP@ssw0rd!", &hash));
        let res = router.handle(
            &Request::get("http://localhost/api/auth/session")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_forgot_password_only_mails_verified_active_users() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (unverified, _) = create_test_user_with_session(&ctx);
        let (disabled, _) = create_test_user_with_session(&ctx);
        verify_email(&ctx, &disabled);
        ctx.database
            .execute("UPDATE users SET active = 0 WHERE id = ?", disabled.id)
            .unwrap();
        for login in ["nobody", &unverified.email, &disabled.email] {
            assert_eq!(forgot(&router, login), Status::NoContent);
        }
        assert!(ctx.mailer.sent().is_empty());
    }

    #[test]
    fn test_forgot_password_limits() {
        let ctx = Context {
            mailer: Mailer::Disabled,
            ..Context::with_test_database().unwrap()
        };
        assert_eq!(forgot(&router(ctx), "user"), Status::ServiceUnavailable);

        let router = router(Context::with_test_database().unwrap());
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            assert_eq!(forgot(&router, "nobody"), Status::NoContent);
        }
        assert_eq!(forgot(&router, "nobody"), Status::TooManyRequests);
    }
}

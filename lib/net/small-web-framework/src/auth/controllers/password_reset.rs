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

use crate::auth::controllers::users::revoke_user_sessions;
use crate::auth::models::user::User;
use crate::auth::models::user::validators::has_password_complexity;
use crate::auth::password::{UNUSABLE_PASSWORD_HASH, password_hash};
use crate::auth::{Auth, api, ip_network, mails, password_reset};
use crate::{RequestExt, field_error};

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
    let body: ForgotPasswordBody = req.validated_body::<api::ForgotPasswordBody, _>()?;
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
mod test {
    use small_mailer::Mailer;
    use small_router::Router;

    use super::*;
    use crate::auth::RateLimiter;
    use crate::auth::test_utils::{insert_test_session, insert_test_user, router};

    fn post(router: &Router<Auth>, path: &str, body: serde_json::Value) -> Response {
        router.handle(
            &Request::post(format!("http://localhost/api/auth/{path}"))
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }

    fn forgot(router: &Router<Auth>, email: &str) -> Status {
        post(
            router,
            "forgot-password",
            serde_json::json!({ "email": email }),
        )
        .status
    }

    fn reset(router: &Router<Auth>, token: &str, password: &str) -> Status {
        post(
            router,
            "reset-password",
            serde_json::json!({ "token": token, "password": password }),
        )
        .status
    }

    fn mailed_token(ctx: &Auth) -> String {
        let mail = ctx.mailer.sent().pop().unwrap();
        let link = mail
            .body
            .lines()
            .find(|line| line.contains("/auth/reset-password#"))
            .unwrap();
        link.split_once('#').unwrap().1.to_string()
    }

    #[test]
    fn test_reset_password() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "john-session");

        assert_eq!(forgot(&router, "JOHN@example.com"), Status::NoContent);
        assert_eq!(ctx.mailer.sent()[0].to, "john@example.com");
        let token = mailed_token(&ctx);

        // A rejected password doesn't use up the link
        assert_eq!(reset(&router, &token, "weak"), Status::BadRequest);
        assert_eq!(reset(&router, &token, "NewP@ssw0rd!"), Status::NoContent);
        assert_eq!(reset(&router, &token, "OtherP@ss1!"), Status::BadRequest);

        // Only the new password works and all sessions are ended
        let login = |password: &str| {
            post(
                &router,
                "login",
                serde_json::json!({ "email": "john@example.com", "password": password }),
            )
            .status
        };
        assert_eq!(login("password123"), Status::Unauthorized);
        assert_eq!(login("NewP@ssw0rd!"), Status::Ok);
        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate").bearer_auth("john-session"),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    #[test]
    fn test_forgot_password_hides_accounts() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        ctx.insert_user(User {
            email: "oidc@example.com".to_string(),
            password: UNUSABLE_PASSWORD_HASH.to_string(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(forgot(&router, "nobody@example.com"), Status::NoContent);
        assert_eq!(forgot(&router, "oidc@example.com"), Status::NoContent);
        assert!(ctx.mailer.sent().is_empty());
    }

    #[test]
    fn test_forgot_password_is_limited_per_address() {
        let ctx = Auth {
            rate_limiter: Some(Default::default()),
            ..Auth::with_test_database()
        };
        let router = router(ctx);
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            assert_eq!(forgot(&router, "nobody@example.com"), Status::NoContent);
        }
        assert_eq!(
            forgot(&router, "nobody@example.com"),
            Status::TooManyRequests
        );
    }

    #[test]
    fn test_password_reset_disabled() {
        let mut without_reset = Auth::with_test_database();
        without_reset.options.password_reset = false;
        let without_mail = Auth {
            mailer: Mailer::Disabled,
            ..Auth::with_test_database()
        };
        for ctx in [without_reset, without_mail] {
            let router = router(ctx);
            assert_eq!(forgot(&router, "john@example.com"), Status::Forbidden);
            assert_eq!(reset(&router, "token", "NewP@ssw0rd!"), Status::Forbidden);
        }
    }

    #[test]
    fn test_email_change_revokes_links() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "john-session");
        forgot(&router, "john@example.com");

        let update = |current_password: &str| {
            router
                .handle(
                    &Request::put(format!("http://localhost/api/users/{}", user.id))
                        .bearer_auth("john-session")
                        .header("Content-Type", "application/json")
                        .body(
                            serde_json::json!({
                                "firstName": "John",
                                "lastName": "Doe",
                                "email": "new@example.com",
                                "currentPassword": current_password,
                                "theme": "system",
                                "language": "en",
                                "role": "normal",
                            })
                            .to_string(),
                        ),
                )
                .status
        };
        // A stolen session can't take over the account with a new email
        assert_eq!(update("wrongpassword"), Status::BadRequest);
        assert_eq!(update("password123"), Status::Ok);
        assert_eq!(
            reset(&router, &mailed_token(&ctx), "NewP@ssw0rd!"),
            Status::BadRequest
        );
    }
}

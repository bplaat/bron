/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_mailer::Mailer;
use small_router::Router;

use super::*;
use crate::RateLimiter;
use crate::test_utils::{insert_test_session, insert_test_user, router};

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
        &Request::get("http://localhost/api/auth/validate")
            .header("Authorization", "Bearer john-session"),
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
                    .header("Authorization", "Bearer john-session")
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

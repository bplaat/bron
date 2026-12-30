/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::Arc;

use bsql::query_args;

use super::*;
use crate::RateLimiter;
use crate::oidc::AuthConfig;
use crate::oidc::test::test_oidc_client;
use crate::test_utils::{insert_test_session, insert_test_user, router};

fn rate_limited_test_context() -> Auth {
    Auth {
        rate_limiter: Some(Arc::default()),
        ..Auth::with_test_database()
    }
}

fn oidc_test_context(password_enabled: bool) -> Auth {
    Auth {
        auth_config: Arc::new(AuthConfig {
            password_enabled,
            oidc: Some(test_oidc_client()),
        }),
        ..rate_limited_test_context()
    }
}

fn identity(subject: &str, email: &str, email_verified: bool) -> OidcIdentity {
    OidcIdentity {
        subject: subject.to_string(),
        email: Some(email.to_string()),
        email_verified,
        first_name: "Jane".to_string(),
        last_name: "Doe".to_string(),
        groups: None,
    }
}

#[test]
fn test_auth_config_password_only() {
    let ctx = Auth::with_test_database();
    let router = router(ctx);

    let res = router.handle(&Request::get("http://localhost/api/auth/config"));
    assert_eq!(res.status, Status::Ok);
    let config = serde_json::from_slice::<api::AuthConfigResponse>(&res.body).unwrap();
    assert!(config.password_enabled);
    assert_eq!(config.oidc_name, None);
}

#[test]
fn test_auth_config_oidc_only() {
    let router = router(oidc_test_context(false));

    let res = router.handle(&Request::get("http://localhost/api/auth/config"));
    assert_eq!(res.status, Status::Ok);
    let config = serde_json::from_slice::<api::AuthConfigResponse>(&res.body).unwrap();
    assert!(!config.password_enabled);
    assert_eq!(config.oidc_name.as_deref(), Some("Authentik"));
}

#[test]
fn test_auth_login_password_disabled() {
    let ctx = oidc_test_context(false);
    let router = router(ctx.clone());
    insert_test_user(&ctx, "John", "Doe", "john@example.com");

    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"john@example.com","password":"password123"}"#),
    );
    assert_eq!(res.status, Status::Forbidden);
}

#[test]
fn test_auth_login_user_without_password() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    ctx.insert_user(User {
        email: "jane@example.com".to_string(),
        password: UNUSABLE_PASSWORD_HASH.to_string(),
        ..Default::default()
    })
    .unwrap();

    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"jane@example.com","password":"password123"}"#),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_auth_oidc_disabled() {
    let ctx = Auth::with_test_database();
    let router = router(ctx);

    let res = router.handle(&Request::get("http://localhost/api/auth/oidc/authorize"));
    assert_eq!(res.status, Status::NotFound);
    let res = router.handle(
        &Request::post("http://localhost/api/auth/oidc/callback")
            .header("Content-Type", "application/json")
            .body(r#"{"code":"code","state":"state"}"#),
    );
    assert_eq!(res.status, Status::NotFound);
}

#[test]
fn test_auth_oidc_authorize() {
    let router = router(oidc_test_context(true));

    let res = router.handle(&Request::get("http://localhost/api/auth/oidc/authorize"));
    assert_eq!(res.status, Status::TemporaryRedirect);
    let location = res.headers.get("Location").unwrap();
    assert!(location.starts_with("https://auth.example.com/application/o/authorize/?"));
    let cookie = res.headers.get("Set-Cookie").unwrap();
    assert!(cookie.starts_with("small_web_framework_oidc_login="));
    assert!(cookie.contains("; HttpOnly; SameSite=Lax; Secure"));
}

#[test]
fn test_auth_oidc_authorize_app_challenge() {
    let router = router(oidc_test_context(true));

    let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    let res = router.handle(&Request::get(format!(
        "http://localhost/api/auth/oidc/authorize?appChallenge={challenge}"
    )));
    assert_eq!(res.status, Status::TemporaryRedirect);
    let cookie = res.headers.get("Set-Cookie").unwrap();
    assert!(cookie.contains(&format!(".{challenge};")));

    let res = router.handle(&Request::get(
        "http://localhost/api/auth/oidc/authorize?appChallenge=short",
    ));
    assert_eq!(res.status, Status::BadRequest);
}

#[test]
fn test_auth_oidc_app_login() {
    let ctx = oidc_test_context(true);
    let router = router(ctx.clone());
    let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let app_login = |code: &str, verifier: &str| {
        router.handle(
            &Request::post("http://localhost/api/auth/oidc/app-login")
                .header("Content-Type", "application/json")
                .body(format!(
                    r#"{{"code":"{code}","codeVerifier":"{verifier}"}}"#
                )),
        )
    };

    // The app collects the login once with the verifier of its challenge
    let code = ctx
        .oidc_app_logins
        .insert(
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
            user.id,
        )
        .unwrap();
    assert_eq!(
        app_login(&code, &"x".repeat(43)).status,
        Status::Unauthorized
    );
    let code = ctx
        .oidc_app_logins
        .insert(
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
            user.id,
        )
        .unwrap();
    let res = app_login(&code, verifier);
    assert_eq!(res.status, Status::Ok);
    let login = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
    assert_eq!(login.user_id, user.id);
    assert_eq!(app_login(&code, verifier).status, Status::Unauthorized);
}

#[test]
fn test_auth_oidc_app_login_disabled() {
    let router = router(Auth::with_test_database());
    let res = router.handle(
        &Request::post("http://localhost/api/auth/oidc/app-login")
            .header("Content-Type", "application/json")
            .body(
                r#"{"code":"code","codeVerifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"}"#,
            ),
    );
    assert_eq!(res.status, Status::NotFound);
}

#[test]
fn test_auth_oidc_callback_not_started_in_browser() {
    let router = router(oidc_test_context(true));

    // A callback link without the login cookie of this browser is rejected (login CSRF)
    let res = router.handle(
        &Request::post("http://localhost/api/auth/oidc/callback")
            .header("Content-Type", "application/json")
            .body(r#"{"code":"code","state":"state"}"#),
    );
    assert_eq!(res.status, Status::Unauthorized);
    assert!(
        res.headers
            .get("Set-Cookie")
            .unwrap()
            .starts_with("small_web_framework_oidc_login=; ")
    );

    // A login cookie for another state is rejected too
    let res = router.handle(
        &Request::post("http://localhost/api/auth/oidc/callback")
            .header("Content-Type", "application/json")
            .header(
                "Cookie",
                format!(
                    "small_web_framework_oidc_login=other.nonce.verifier.{}.",
                    Timestamp::now().as_second()
                ),
            )
            .body(r#"{"code":"code","state":"state"}"#),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_auth_oidc_callback_rate_limiting() {
    let router = router(oidc_test_context(true));
    let callback = || {
        router.handle(
            &Request::post("http://localhost/api/auth/oidc/callback")
                .header("Content-Type", "application/json")
                .body(r#"{"code":"code","state":"state"}"#),
        )
    };
    for _ in 0..RateLimiter::MAX_ATTEMPTS {
        assert_eq!(callback().status, Status::Unauthorized);
    }
    assert_eq!(callback().status, Status::TooManyRequests);
}

#[test]
fn test_oidc_user_known_subject() {
    let ctx = Auth::with_test_database();
    let user = User {
        email: "jane@example.com".to_string(),
        oidc_subject: Some("subject".to_string()),
        ..Default::default()
    };
    ctx.insert_user(user.clone()).unwrap();

    // Known identities log in without email checks
    let found = find_or_create_oidc_user(&ctx, identity("subject", "other@example.com", false))
        .unwrap()
        .unwrap();
    assert_eq!(found.id, user.id);
}

#[test]
fn test_oidc_user_link_by_verified_email() {
    let ctx = Auth::with_test_database();
    let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

    assert!(
        find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", false))
            .unwrap()
            .is_none()
    );
    let linked = find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", true))
        .unwrap()
        .unwrap();
    assert_eq!(linked.id, user.id);
    assert_eq!(
        ctx.database
            .query_some::<Option<String>>("SELECT oidc_subject FROM users WHERE id = ?", user.id)
            .unwrap()
            .as_deref(),
        Some("subject")
    );

    // A linked user can't be taken over by another identity with the same email
    assert!(
        find_or_create_oidc_user(&ctx, identity("other", "jane@example.com", true))
            .unwrap()
            .is_none()
    );
}

#[test]
fn test_oidc_user_link_email_ignores_case() {
    let ctx = Auth::with_test_database();
    let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

    let linked = find_or_create_oidc_user(&ctx, identity("subject", "Jane@Example.com", true))
        .unwrap()
        .unwrap();
    assert_eq!(linked.id, user.id);
}

#[test]
fn test_sync_user_role() {
    let ctx = Auth::with_test_database();
    let mut user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
    insert_test_session(&ctx, user.id, "jane-session");
    let user_id = user.id;
    let stored_role = || {
        ctx.database
            .query_some::<UserRole>("SELECT role FROM users WHERE id = ?", user_id)
            .unwrap()
    };
    let active_sessions = || {
        ctx.database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ?",
                (user_id, Timestamp::now()),
            )
            .unwrap()
    };

    // Promotion keeps the sessions
    sync_user_role(&ctx, &mut user, UserRole::Admin).unwrap();
    assert_eq!(user.role, UserRole::Admin);
    assert_eq!(stored_role(), UserRole::Admin);
    assert_eq!(active_sessions(), 1);

    // Demotion ends the sessions that still have admin rights
    sync_user_role(&ctx, &mut user, UserRole::Normal).unwrap();
    assert_eq!(stored_role(), UserRole::Normal);
    assert_eq!(active_sessions(), 0);
}

#[test]
fn test_oidc_user_register() {
    let ctx = Auth::with_test_database();

    let user = find_or_create_oidc_user(&ctx, identity("subject", "jane@example.com", true))
        .unwrap()
        .unwrap();
    assert_eq!(user.first_name, "Jane");
    assert_eq!(user.email, "jane@example.com");
    assert_eq!(user.password, UNUSABLE_PASSWORD_HASH);
    assert_eq!(user.oidc_subject.as_deref(), Some("subject"));
    assert_eq!(
        ctx.database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM users WHERE oidc_subject = 'subject'",
                ()
            )
            .unwrap(),
        1
    );
}

#[test]
fn test_auth_login() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    insert_test_user(&ctx, "John", "Doe", "john@example.com");

    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"john@example.com","password":"password123"}"#),
    );
    assert_eq!(res.status, Status::Ok);
    let response = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
    assert!(!response.token.is_empty());
}

#[test]
fn test_auth_login_incorrect_password() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    insert_test_user(&ctx, "John", "Doe", "john@example.com");

    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"john@example.com","password":"wrongpassword"}"#),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_auth_login_non_existent_email() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());

    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"notfound@example.com","password":"password123"}"#),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_auth_logout() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
    insert_test_session(&ctx, user.id, "test-token-123");

    let res = router.handle(
        &Request::post("http://localhost/api/auth/logout")
            .header("Authorization", "Bearer test-token-123"),
    );
    assert_eq!(res.status, Status::NoContent);
    let expired_session = query_args!(
        Session,
        ctx.database,
        format!(
            "SELECT {} FROM sessions WHERE token_hash = :token_hash LIMIT 1",
            Session::columns()
        ),
        Args {
            token_hash: hash_token("test-token-123")
        }
    )
    .unwrap()
    .next()
    .map(|r| r.unwrap())
    .unwrap();
    assert!(expired_session.expires_at <= Timestamp::now());
}

#[test]
fn test_get_authenticated_user_valid_token() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
    insert_test_session(&ctx, user.id, "valid-token-456");

    let res = router.handle(
        &Request::get("http://localhost/api/auth/validate")
            .header("Authorization", "Bearer valid-token-456"),
    );
    assert_eq!(res.status, Status::Ok);
}

#[test]
fn test_get_authenticated_user_invalid_token() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());

    let res = router.handle(
        &Request::get("http://localhost/api/auth/validate")
            .header("Authorization", "Bearer invalid-token"),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_get_authenticated_user_expired_session() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

    // Expired session - can't use insert_test_session since it sets a future expiry
    ctx.insert_session(Session {
        user_id: user.id,
        token_hash: hash_token("expired-token-789"),
        expires_at: Timestamp::now() - Duration::from_secs(3600),
        ..Default::default()
    })
    .unwrap();

    let res = router.handle(
        &Request::get("http://localhost/api/auth/validate")
            .header("Authorization", "Bearer expired-token-789"),
    );
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_auth_login_rate_limiting() {
    let ctx = rate_limited_test_context();
    let router = router(ctx.clone());
    insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

    // The first RateLimiter::MAX_ATTEMPTS attempts should proceed (wrong password returns 401)
    for _ in 0..RateLimiter::MAX_ATTEMPTS {
        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .body(r#"{"email":"jane@example.com","password":"wrongpassword"}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }

    // The next attempt must be rejected with 429 before even checking credentials
    let res = router.handle(
        &Request::post("http://localhost/api/auth/login")
            .header("Content-Type", "application/json")
            .body(r#"{"email":"jane@example.com","password":"password123"}"#),
    );
    assert_eq!(res.status, Status::TooManyRequests);
}

#[test]
fn test_login_alert_for_new_devices() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    insert_test_user(&ctx, "John", "Doe", "john@example.com");
    let login = |user_agent: &str| {
        let res = router.handle(
            &Request::post("http://localhost/api/auth/login")
                .header("Content-Type", "application/json")
                .header("User-Agent", user_agent)
                .body(r#"{"email":"john@example.com","password":"password123"}"#),
        );
        assert_eq!(res.status, Status::Ok);
        ctx.mailer.sent().len()
    };
    let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

    // No mails for the first login and known devices
    assert_eq!(login(firefox), 0);
    assert_eq!(login(firefox), 0);
    assert_eq!(login("curl/8.0"), 1);
    assert_eq!(login("curl/8.0"), 1);
    let mail = ctx.mailer.sent().remove(0);
    assert_eq!(mail.to, "john@example.com");
    assert!(mail.body.contains("Device: curl"));
}

#[test]
fn test_app_logins_disabled() {
    let mut ctx = oidc_test_context(true);
    ctx.options.app_logins = false;
    let res = router(ctx).handle(&Request::get(
        "http://localhost/api/auth/oidc/authorize?appChallenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
    ));
    assert_eq!(res.status, Status::BadRequest);
}

#[test]
fn test_own_login_gives_no_extra_attempts() {
    let ctx = rate_limited_test_context();
    let router = router(ctx.clone());
    insert_test_user(&ctx, "John", "Doe", "john@example.com");
    let login = |email: &str, password: &str| {
        router
            .handle(
                &Request::post("http://localhost/api/auth/login")
                    .header("Content-Type", "application/json")
                    .body(format!(r#"{{"email":"{email}","password":"{password}"}}"#)),
            )
            .status
    };
    for _ in 0..RateLimiter::MAX_ATTEMPTS - 1 {
        assert_eq!(login("jane@example.com", "guess123"), Status::Unauthorized);
    }
    // The case of the email doesn't matter
    assert_eq!(login("John@Example.com", "password123"), Status::Ok);
    assert_eq!(login("jane@example.com", "guess123"), Status::Unauthorized);
    assert_eq!(
        login("jane@example.com", "guess123"),
        Status::TooManyRequests
    );
}

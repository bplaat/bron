/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;
use crate::Auth;
use crate::models::user::UserRole;
use crate::test_utils::{create_test_user_with_session_and_role, router};

#[test]
fn test_unauthed() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());

    let res = router.handle(&Request::with_url("http://localhost/api/auth/validate"));
    assert_eq!(res.status, Status::Unauthorized);
}

#[test]
fn test_authed() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());

    // Create a test user and session
    let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

    // Add Authorization header to request
    let req = Request::with_url("http://localhost/api/auth/validate")
        .header("Authorization", format!("Bearer {token}"));
    let res = router.handle(&req);
    assert_eq!(res.status, Status::Ok);
}

#[test]
fn test_session_sliding_window_refresh() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    let (user, _) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);

    // Insert a session expiring in 15 days - below the 30-day refresh threshold
    let token = "sliding-window-token";
    let short_expiry = Timestamp::now() + Duration::from_secs(15 * 24 * 60 * 60);
    ctx.insert_session(Session {
        user_id: user.id,
        token_hash: hash_token(token),
        expires_at: short_expiry,
        ..Default::default()
    })
    .unwrap();

    // Trigger the auth layer via any authed endpoint
    let res = router.handle(
        &Request::with_url("http://localhost/api/auth/validate")
            .header("Authorization", format!("Bearer {token}")),
    );
    assert_eq!(res.status, Status::Ok);

    // The session expiry must now be approximately now + 90 days (> 80 days away)
    let min_expected = Timestamp::now() + Duration::from_secs(80 * 24 * 60 * 60);
    let updated_session = ctx
        .database
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE token_hash = ? LIMIT 1",
                Session::columns()
            ),
            hash_token(token),
        )
        .unwrap()
        .next()
        .map(|r| r.unwrap())
        .unwrap();
    assert!(
        updated_session.expires_at > min_expected,
        "expires_at should have been extended beyond 80 days"
    );
}

#[test]
fn test_database_error_returns_internal_server_error() {
    let ctx = Auth::with_test_database();
    let router = router(ctx.clone());
    ctx.database
        .execute("DROP TABLE sessions", ())
        .expect("Can't remove sessions table");

    let req = Request::with_url("http://localhost/api/auth/validate")
        .header("Authorization", "Bearer test-token");
    let res = router.handle(&req);

    assert_eq!(res.status, Status::InternalServerError);
}

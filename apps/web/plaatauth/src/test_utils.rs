/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use jiff::Timestamp;
use small_http::{Method, Request};
use uuid::Uuid;

use crate::consts::{SESSION_EXPIRY_SECONDS, TOTP_DIGITS, TOTP_PERIOD};
use crate::context::{Context, DatabaseHelpers};
use crate::crypto::{hash_token, password_hash, random_token};
use crate::layers::CSRF_HEADER;
use crate::models::{App, AppKind, Group, Session, User, UserRole};

pub(crate) const TEST_PASSWORD: &str = "password123";
pub(crate) const TEST_TOTP_SECRET: &str = "JBSWY3DPEHPK3PXP";

static TEST_PASSWORD_HASH: LazyLock<String> = LazyLock::new(|| password_hash(TEST_PASSWORD));

pub(crate) fn insert_test_user(ctx: &Context, username: &str) -> User {
    let user = User {
        username: username.to_string(),
        email: format!("{username}@example.com"),
        name: "Test User".to_string(),
        password: TEST_PASSWORD_HASH.clone(),
        ..Default::default()
    };
    ctx.database.insert_user(&user).expect("Database error");
    user
}

/// Insert a session for the user, returns its token
pub(crate) fn insert_test_session(ctx: &Context, user_id: Uuid) -> String {
    let token = random_token();
    ctx.database
        .insert_session(&Session {
            user_id,
            token_hash: hash_token(&token),
            expires_at: Timestamp::now() + Duration::from_secs(SESSION_EXPIRY_SECONDS),
            ..Default::default()
        })
        .expect("Database error");
    token
}

pub(crate) fn create_test_user_with_session(ctx: &Context) -> (User, String) {
    static NEXT_USER: AtomicUsize = AtomicUsize::new(0);
    let user = insert_test_user(
        ctx,
        &format!("user{}", NEXT_USER.fetch_add(1, Ordering::Relaxed)),
    );
    let token = insert_test_session(ctx, user.id);
    (user, token)
}

pub(crate) fn create_test_admin_with_session(ctx: &Context) -> (User, String) {
    let (mut user, token) = create_test_user_with_session(ctx);
    ctx.database
        .execute(
            "UPDATE users SET role = ? WHERE id = ?",
            (UserRole::Admin, user.id),
        )
        .expect("Database error");
    user.role = UserRole::Admin;
    (user, token)
}

pub(crate) fn session_cookie(token: &str) -> String {
    format!("plaatauth_session={token}")
}

/// An API request of the web app with session cookie, CSRF header and JSON body
pub(crate) fn api_request(
    method: &str,
    path: &str,
    token: &str,
    body: serde_json::Value,
) -> Request {
    let method = match method {
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "DELETE" => Method::Delete,
        _ => Method::Get,
    };
    let req = Request::with_method_and_url(method, format!("http://localhost{path}"))
        .header("Cookie", session_cookie(token))
        .header(CSRF_HEADER.0, CSRF_HEADER.1);
    if body.is_null() {
        req
    } else {
        req.header("Content-Type", "application/json")
            .body(body.to_string())
    }
}

pub(crate) fn current_totp_code(secret: &str) -> String {
    let secret = otp::base32_decode(secret).unwrap();
    let step = Timestamp::now().as_second() as u64 / TOTP_PERIOD;
    otp::hotp(&secret, step, otp::OtpAlgorithm::Sha1, TOTP_DIGITS, false)
}

pub(crate) fn urlencode(value: &str) -> String {
    serde_urlencoded::to_string([("v", value)]).unwrap()[2..].to_string()
}

#[derive(Clone)]
pub(crate) struct TestClient {
    pub id: Uuid,
    pub client_id: String,
    pub secret: Option<String>,
}

/// An OIDC app with the redirect URI `https://notes.example.com/auth/callback`
pub(crate) fn insert_test_oidc_app(ctx: &Context, slug: &str, public: bool) -> TestClient {
    let secret = (!public).then(random_token);
    let app = App {
        slug: slug.to_string(),
        name: slug.to_string(),
        kind: AppKind::Oidc,
        launch_url: Some("https://notes.example.com".to_string()),
        client_id: Some(random_token()),
        client_secret_hash: secret.as_deref().map(hash_token),
        redirect_uris: "https://notes.example.com/auth/callback".to_string(),
        ..Default::default()
    };
    insert_app(ctx, &app);
    TestClient {
        id: app.id,
        client_id: app.client_id.unwrap(),
        secret,
    }
}

pub(crate) fn insert_test_forward_auth_app(ctx: &Context, slug: &str, host: &str) -> App {
    let app = App {
        slug: slug.to_string(),
        name: slug.to_string(),
        kind: AppKind::ForwardAuth,
        host: Some(host.to_string()),
        ..Default::default()
    };
    insert_app(ctx, &app);
    app
}

fn insert_app(ctx: &Context, app: &App) {
    ctx.database
        .execute(
            format!(
                "INSERT INTO apps ({}) VALUES ({})",
                App::columns(),
                App::values()
            ),
            app.clone(),
        )
        .expect("Database error");
}

pub(crate) fn insert_test_group(ctx: &Context, name: &str, user_ids: &[Uuid]) -> Uuid {
    let group = Group {
        name: name.to_string(),
        ..Default::default()
    };
    ctx.database
        .execute(
            format!(
                "INSERT INTO groups ({}) VALUES ({})",
                Group::columns(),
                Group::values()
            ),
            group.clone(),
        )
        .expect("Database error");
    for user_id in user_ids {
        add_user_to_group(ctx, group.id, *user_id);
    }
    group.id
}

pub(crate) fn add_user_to_group(ctx: &Context, group_id: Uuid, user_id: Uuid) {
    ctx.database
        .execute(
            "INSERT INTO group_users (group_id, user_id) VALUES (?, ?)",
            (group_id, user_id),
        )
        .expect("Database error");
}

pub(crate) fn bind_app_to_user(ctx: &Context, app_id: Uuid, user_id: Uuid) {
    ctx.database
        .execute(
            "INSERT INTO app_bindings (app_id, user_id) VALUES (?, ?)",
            (app_id, user_id),
        )
        .expect("Database error");
}

pub(crate) fn bind_app_to_group(ctx: &Context, app_id: Uuid, group_id: Uuid) {
    ctx.database
        .execute(
            "INSERT INTO app_bindings (app_id, group_id) VALUES (?, ?)",
            (app_id, group_id),
        )
        .expect("Database error");
}

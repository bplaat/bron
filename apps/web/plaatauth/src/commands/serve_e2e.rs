/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_web_framework::commands::Command;

use crate::context::{Context, DatabaseHelpers};
use crate::crypto::{hash_token, password_hash};
use crate::models::{App, AppKind, Group, User, UserRole};
use crate::router;

pub(crate) fn command() -> Command {
    Command::new(
        "serve-e2e",
        "Start the HTTP server with an in-memory test database for the E2E tests",
    )
    .run(|_| {
        // It binds first, so the origin has the free port
        let listener = small_web_framework::bind(true);
        let port = listener.local_addr()?.port();
        let ctx = Context::with_memory_database(format!("http://127.0.0.1:{port}"))?;
        seed_e2e(&ctx)?;
        small_web_framework::serve(listener, router(ctx));
        Ok(())
    })
}

/// The users, group and app of the E2E tests
fn seed_e2e(ctx: &Context) -> Result<()> {
    let group = Group {
        name: "everyone".to_string(),
        ..Default::default()
    };
    ctx.database.execute(
        format!(
            "INSERT INTO groups ({}) VALUES ({})",
            Group::columns(),
            Group::values()
        ),
        group.clone(),
    )?;
    for (username, role) in [
        ("test", UserRole::Normal),
        ("admin", UserRole::Admin),
        ("mfa", UserRole::Normal),
    ] {
        let user = User {
            username: username.to_string(),
            email: format!("{username}@example.com"),
            name: format!("Test {username}"),
            password: password_hash("Password123!"),
            email_verified_at: (username != "test").then(jiff::Timestamp::now),
            role,
            ..Default::default()
        };
        ctx.database.insert_user(&user)?;
        ctx.database.execute(
            "INSERT INTO group_users (group_id, user_id) VALUES (?, ?)",
            (group.id, user.id),
        )?;
    }

    let app = App {
        slug: "e2e".to_string(),
        name: "E2E App".to_string(),
        kind: AppKind::Oidc,
        launch_url: Some(format!("{}/e2e", ctx.server_origin)),
        client_id: Some("e2e-client".to_string()),
        client_secret_hash: Some(hash_token("e2e-secret")),
        redirect_uris: format!("{}/e2e/callback", ctx.server_origin),
        ..Default::default()
    };
    ctx.database.execute(
        format!(
            "INSERT INTO apps ({}) VALUES ({})",
            App::columns(),
            App::values()
        ),
        app.clone(),
    )?;
    ctx.database.execute(
        "INSERT INTO app_bindings (app_id, group_id) VALUES (?, ?)",
        (app.id, group.id),
    )?;
    Ok(())
}

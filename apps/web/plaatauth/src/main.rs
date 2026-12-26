/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;
use std::net::{Ipv4Addr, TcpListener};
use std::process::exit;

use anyhow::Result;
use log::info;
use small_router::{Router, RouterBuilder};

use crate::args::{Subcommand, parse_args, subcommand_help};
use crate::context::Context;
use crate::controllers::*;

mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod args;
mod cli;
mod consts;
mod context;
mod controllers;
mod cookies;
mod crypto;
mod import;
mod keys;
mod layers;
mod mfa;
mod models;
mod rate_limit;
mod tasks;
#[cfg(test)]
mod test_utils;

pub(crate) fn router(ctx: Context) -> Router<Context> {
    // OIDC and forward auth routes, they check their own session cookies
    let router = RouterBuilder::<Context>::with(ctx)
        .pre_layer(layers::log_pre_layer)
        .post_layer(layers::security_headers_post_layer)
        .pre_layer(layers::cors_pre_layer)
        .post_layer(layers::cors_post_layer)
        .get("/.well-known/openid-configuration", oidc_discovery)
        .get("/oauth/jwks", oidc_jwks)
        .get("/oauth/authorize", oidc_authorize)
        .post("/oauth/authorize", oidc_authorize)
        .post("/oauth/token", oidc_token)
        .get("/oauth/userinfo", oidc_userinfo)
        .post("/oauth/userinfo", oidc_userinfo)
        .post("/oauth/revoke", oidc_revoke)
        .get("/oauth/logout", oidc_end_session)
        .post("/oauth/logout", oidc_end_session)
        .any("/forward-auth/traefik", forward_auth_traefik)
        .get("/forward-auth/start", forward_auth_start);

    // Guest routes
    let router = router
        .pre_layer(layers::csrf_pre_layer)
        .pre_layer(layers::auth_optional_pre_layer)
        .get("/api", home)
        .get("/api/auth/config", auth_config)
        .post("/api/auth/login", auth_login)
        .post("/api/auth/login/mfa", auth_login_mfa)
        .post("/api/auth/verify-email", auth_verify_email)
        .post("/api/auth/forgot-password", auth_forgot_password)
        .post("/api/auth/reset-password", auth_reset_password)
        .pre_layer(layers::spa_file_server_pre_layer);

    // Authed routes
    let router = router
        .pre_layer(layers::auth_required_pre_layer)
        .get("/api/auth/session", auth_session)
        .post("/api/auth/logout", auth_logout)
        .put("/api/account", account_update)
        .post("/api/account/change-password", account_change_password)
        .post("/api/account/mfa/setup", account_mfa_setup)
        .post("/api/account/mfa/enable", account_mfa_enable)
        .post("/api/account/mfa/disable", account_mfa_disable)
        .post(
            "/api/account/mfa/recovery-codes",
            account_mfa_recovery_codes,
        )
        .post("/api/account/verify-email", account_verify_email)
        .get("/api/account/apps", account_apps_index)
        .delete("/api/account/apps/:app_id", account_apps_revoke)
        .get("/api/account/sessions", account_sessions)
        .delete("/api/account/sessions/:session_id", account_sessions_delete)
        .get("/api/apps", apps_index)
        .get("/api/apps/:app_id/icon", apps_icon);

    // Admin routes
    router
        .pre_layer(layers::admin_required_pre_layer)
        .get("/api/admin/users", admin_users_index)
        .post("/api/admin/users", admin_users_create)
        .put("/api/admin/users/:user_id", admin_users_update)
        .delete("/api/admin/users/:user_id", admin_users_delete)
        .delete("/api/admin/users/:user_id/mfa", admin_users_mfa_delete)
        .get("/api/admin/groups", admin_groups_index)
        .post("/api/admin/groups", admin_groups_create)
        .put("/api/admin/groups/:group_id", admin_groups_update)
        .delete("/api/admin/groups/:group_id", admin_groups_delete)
        .get("/api/admin/apps", admin_apps_index)
        .post("/api/admin/apps", admin_apps_create)
        .put("/api/admin/apps/:app_id", admin_apps_update)
        .delete("/api/admin/apps/:app_id", admin_apps_delete)
        .post("/api/admin/apps/:app_id/secret", admin_apps_secret)
        .put("/api/admin/apps/:app_id/icon", admin_apps_icon)
        .get("/api/admin/events", admin_events_index)
        .build()
}

/// Test users and an OIDC app they may use for the E2E tests
fn seed_e2e(ctx: &Context) -> Result<()> {
    use crate::context::DatabaseHelpers;
    use crate::crypto::{hash_token, password_hash};
    use crate::models::{App, AppKind, Group, User, UserRole};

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

fn main() {
    // Load environment variables
    _ = dotenvy::from_path(".env");

    // Parse args
    let args = parse_args();
    if args.subcommand == Subcommand::Help {
        subcommand_help();
        return;
    }
    if args.subcommand == Subcommand::Version {
        println!("plaatauth v{}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // Init logger, the api command only prints the response
    if !matches!(args.subcommand, Subcommand::Api(_)) {
        simple_logger::init().expect("Failed to init logger");
    }

    // E2E server binds first, so the origin has the random port
    let e2e = args.subcommand == Subcommand::ServeE2e;
    let http_port = env::var("SERVER_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or(if e2e { 0 } else { 8080 });
    let bind = || {
        let host = if e2e {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        TcpListener::bind((host, http_port))
            .unwrap_or_else(|_| panic!("Can't bind to port: {http_port}"))
    };

    let (context, listener) = if e2e {
        let listener = bind();
        let port = listener
            .local_addr()
            .expect("Can't get server address")
            .port();
        let ctx = Context::with_memory_database(format!("http://127.0.0.1:{port}"))
            .expect("Can't create E2E test database");
        seed_e2e(&ctx).expect("Can't seed E2E test database");
        (ctx, Some(listener))
    } else {
        let data_path = env::var("DATA_PATH").unwrap_or_else(|_| ".".to_string());
        if let Err(err) = std::fs::create_dir_all(&data_path) {
            log::warn!("Could not create data directory {data_path}: {err}");
        }
        let origin = context::server_origin_from_env().unwrap_or_else(|err| {
            eprintln!("{err}");
            exit(1);
        });
        let ctx = Context::with_database(format!("{data_path}/database.db"), origin)
            .expect("Can't create context");
        (ctx, None)
    };

    match args.subcommand {
        Subcommand::ImportAuthentik => {
            let Some(path) = args.path else {
                eprintln!("Usage: plaatauth import-authentik <path>");
                exit(1);
            };
            match import::run(&path, &context.database) {
                Ok(message) => println!("{message}"),
                Err(err) => {
                    eprintln!("Import failed: {err:#}");
                    exit(1);
                }
            }
            return;
        }
        Subcommand::Api(api) => match cli::run_api(&api, &context) {
            Ok(success) => exit(i32::from(!success)),
            Err(err) => {
                eprintln!("Error: {err:#}");
                exit(1);
            }
        },
        Subcommand::RotateKey => {
            match keys::SigningKeys::rotate(&context.database) {
                Ok(kid) => println!("Added signing key {kid}, restart the server to use it"),
                Err(err) => {
                    eprintln!("Key rotation failed: {err:#}");
                    exit(1);
                }
            }
            return;
        }
        _ => {}
    }

    if !e2e {
        context::seed_admin(&context.database).expect("Can't create admin account");
    }
    tasks::start_cleanup_task(context.database.clone());

    // Start server
    let listener = listener.unwrap_or_else(bind);
    let port = listener
        .local_addr()
        .expect("Can't get server address")
        .port();
    info!("Server is listening on: http://localhost:{port}/");
    let router = router(context);
    small_http::serve(listener, move |req| router.handle(req));
}

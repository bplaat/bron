/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;
use std::net::{Ipv4Addr, TcpListener};
use std::process::exit;

use log::info;
use small_router::{Router, RouterBuilder};

use crate::args::{Subcommand, parse_args, subcommand_help};
use crate::context::Context;
use crate::controllers::*;

mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod args;
mod consts;
mod context;
mod controllers;
mod imports;
mod layers;
mod models;
mod oidc;
mod tasks;
#[cfg(test)]
mod test_utils;
mod utils;

pub(crate) fn router(ctx: Context) -> Router<Context> {
    // Guests routes
    let router = RouterBuilder::<Context>::with(ctx)
        .pre_layer(layers::log_pre_layer)
        .pre_layer(layers::cors_pre_layer)
        .post_layer(layers::cors_post_layer)
        .pre_layer(layers::auth_optional_pre_layer)
        .get("/api", home)
        // Auth
        .get("/api/auth/config", auth_config)
        .post("/api/auth/login", auth_login)
        .get("/api/auth/oidc/authorize", auth_oidc_authorize)
        .post("/api/auth/oidc/callback", auth_oidc_callback)
        .post("/api/auth/oidc/app-login", auth_oidc_app_login)
        .pre_layer(layers::spa_file_server_pre_layer);

    // Authed routes
    router
        .pre_layer(layers::auth_required_pre_layer)
        // Auth
        .get("/api/auth/validate", auth_validate)
        .post("/api/auth/logout", auth_logout)
        // Users
        .get("/api/users", users_index)
        .post("/api/users", users_create)
        .get("/api/users/:user_id", users_show)
        .put("/api/users/:user_id", users_update)
        .delete("/api/users/:user_id", users_delete)
        .post("/api/users/:user_id/change-password", users_change_password)
        .post("/api/users/:user_id/login", users_login)
        .get("/api/users/:user_id/accounts", users_accounts)
        .post("/api/users/:user_id/accounts", users_accounts_create)
        .post("/api/users/:user_id/accounts/batch", users_accounts_batch)
        .put(
            "/api/users/:user_id/accounts/reorder",
            users_accounts_reorder,
        )
        .get("/api/users/:user_id/groups", users_groups)
        .post("/api/users/:user_id/groups", users_groups_create)
        .put("/api/users/:user_id/groups/reorder", users_groups_reorder)
        .post("/api/users/:user_id/sync", users_sync)
        .get("/api/users/:user_id/exports/2fauth", users_exports_2fauth)
        .get("/api/users/:user_id/exports/otpauth", users_exports_otpauth)
        .get("/api/users/:user_id/sessions", users_sessions)
        // Sessions
        .get("/api/sessions", sessions_index)
        .get("/api/sessions/:session_id", sessions_show)
        .delete("/api/sessions/:session_id", sessions_delete)
        // Accounts
        .get("/api/accounts/:account_id", accounts_show)
        .put("/api/accounts/:account_id", accounts_update)
        .delete("/api/accounts/:account_id", accounts_delete)
        .post("/api/accounts/:account_id/otp", accounts_otp)
        // Groups
        .get("/api/groups/:group_id", groups_show)
        .put("/api/groups/:group_id", groups_update)
        .delete("/api/groups/:group_id", groups_delete)
        // Imports
        .post("/api/imports/parse", imports_parse)
        .build()
}

fn main() {
    // Load environment variables
    _ = dotenvy::dotenv();

    // Parse args
    let args = parse_args();
    if args.subcommand == Subcommand::Help {
        subcommand_help();
        return;
    }
    if args.subcommand == Subcommand::Version {
        println!("plaat2fa v{}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // Init logger
    simple_logger::init().expect("Failed to init logger");

    // Init context
    let data_path = env::var("DATA_PATH").unwrap_or_else(|_| ".".to_string());
    if let Err(e) = std::fs::create_dir_all(&data_path) {
        log::warn!("Could not create data directory {data_path}: {e}");
    }

    let e2e = args.subcommand == Subcommand::ServeE2e;
    let context = if e2e {
        use crate::context::DatabaseHelpers;
        use crate::models::{User, UserRole};
        use crate::utils::password_hash;
        let ctx = Context::with_e2e_database().expect("Can't create E2E test database");
        ctx.database
            .insert_user(User {
                first_name: "Test".to_string(),
                last_name: "User".to_string(),
                email: "test@example.com".to_string(),
                password: password_hash("password"),
                role: UserRole::Normal,
                ..Default::default()
            })
            .expect("Database error");
        ctx.database
            .insert_user(User {
                first_name: "Test".to_string(),
                last_name: "Admin".to_string(),
                email: "testadmin@example.com".to_string(),
                password: password_hash("password"),
                role: UserRole::Admin,
                ..Default::default()
            })
            .expect("Database error");
        ctx
    } else {
        Context::with_database(
            format!("{data_path}/database.db"),
            env::var("SERVER_ORIGIN").unwrap_or_else(|_| "*".to_string()),
        )
        .expect("Can't create context")
    };

    if args.subcommand == Subcommand::Import {
        let (Some(path), Some(email)) = (args.path, args.email) else {
            eprintln!("Usage: plaat2fa import <path> --email <email>");
            exit(1);
        };
        match imports::run(&path, &email, &context) {
            Ok(count) => println!("Imported {count} accounts"),
            Err(error) => {
                eprintln!("Import failed: {error}");
                exit(1);
            }
        }
        return;
    }

    // Start task runner (also handles DB-IP database download on startup)
    let mmdb_path = format!("{data_path}/dbip-city-lite.mmdb");
    tasks::start_task_runner(context.clone(), mmdb_path);

    // Start server
    let http_port = env::var("SERVER_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or(if e2e { 0 } else { 8080 });
    let host = if e2e {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let listener = TcpListener::bind((host, http_port))
        .unwrap_or_else(|_| panic!("Can't bind to port: {http_port}"));
    let port = listener
        .local_addr()
        .expect("Can't get server address")
        .port();
    let router = router(context);
    info!("Server is listening on: http://localhost:{port}/");
    small_http::serve(listener, move |req| router.handle(req));
}

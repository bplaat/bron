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
use small_auth::{User, UserRole, password_hash};
use small_router::{Router, RouterBuilder};

use crate::args::{Subcommand, parse_args, subcommand_help};
use crate::context::Context;
use crate::controllers::*;

#[allow(dead_code)]
mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod args;
mod context;
mod controllers;
mod imports;
mod layers;
mod models;
mod tasks;
#[cfg(test)]
mod test_utils;

pub(crate) fn router(ctx: Context) -> Router<Context> {
    // Guests routes
    let router = RouterBuilder::<Context>::with(ctx)
        .pre_layer(layers::log_pre_layer)
        .pre_layer(layers::cors_pre_layer)
        .post_layer(layers::cors_post_layer)
        .post_layer(layers::security_headers_post_layer)
        .pre_layer(small_auth::auth_optional_pre_layer)
        .get("/api", home);
    let router = small_auth::guest_routes(router).pre_layer(layers::spa_file_server_pre_layer);

    // Authed routes
    small_auth::user_routes(router.pre_layer(small_auth::auth_required_pre_layer))
        // Users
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
    _ = dotenvy::from_path(".env");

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

    // Init logger, the api command only prints the response
    if !matches!(args.subcommand, Subcommand::Api(_)) {
        simple_logger::init().expect("Failed to init logger");
    }

    // Init context
    let data_path = env::var("DATA_PATH").unwrap_or_else(|_| ".".to_string());
    if let Err(e) = std::fs::create_dir_all(&data_path) {
        log::warn!("Could not create data directory {data_path}: {e}");
    }

    let e2e = args.subcommand == Subcommand::ServeE2e;
    let context = if e2e {
        let ctx = Context::with_test_database().expect("Can't create E2E test database");
        ctx.auth.seed_admin().expect("Database error");
        for (last_name, email, role) in [
            ("User", "test@example.com", UserRole::Normal),
            ("Admin", "testadmin@example.com", UserRole::Admin),
        ] {
            ctx.auth
                .insert_user(User {
                    first_name: "Test".to_string(),
                    last_name: last_name.to_string(),
                    email: email.to_string(),
                    password: password_hash("password"),
                    role,
                    ..Default::default()
                })
                .expect("Database error");
        }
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

    if let Subcommand::Api(api) = &args.subcommand {
        let router = router(context.clone());
        let success = small_auth::cli::run_api(api, &context.auth, |req| router.handle(req))
            .unwrap_or_else(|error| {
                eprintln!("Error: {error:#}");
                exit(1);
            });
        exit(i32::from(!success));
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

// MARK: Tests
#[cfg(test)]
mod test {
    use small_http::{Request, Response, Status};

    use super::*;

    fn post(router: &Router<Context>, path: &str, body: &str) -> Response {
        router.handle(
            &Request::post(format!("http://localhost/api/auth/{path}"))
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }

    // The accounts are tested in small-auth, this checks them with the database of the app
    #[test]
    fn test_login_and_password_reset() {
        let mut ctx = Context::with_test_database().unwrap();
        let forgot = r#"{"email":"test@example.com"}"#;

        // Off by default, as it gives whoever reads the mail of a user all their codes
        let res = post(&router(ctx.clone()), "forgot-password", forgot);
        assert_eq!(res.status, Status::Forbidden);
        ctx.auth.options.password_reset = true;
        ctx.auth
            .insert_user(User {
                email: "test@example.com".to_string(),
                password: password_hash("OldP@ssw0rd"),
                ..Default::default()
            })
            .unwrap();
        let router = router(ctx.clone());

        let res = post(&router, "forgot-password", forgot);
        assert_eq!(res.status, Status::NoContent);
        let mail = ctx.auth.mailer.sent().remove(0);
        let (_, link) = mail.body.split_once("/auth/reset-password#").unwrap();
        let token = link.split_whitespace().next().unwrap();
        let reset = format!(r#"{{"token":"{token}","password":"NewP@ssw0rd"}}"#);
        let res = post(&router, "reset-password", &reset);
        assert_eq!(res.status, Status::NoContent);

        let login = |password: &str| {
            let body = format!(r#"{{"email":"test@example.com","password":"{password}"}}"#);
            post(&router, "login", &body)
        };
        assert_eq!(login("OldP@ssw0rd").status, Status::Unauthorized);
        let res = login("NewP@ssw0rd");
        assert_eq!(res.status, Status::Ok);
        let token = serde_json::from_slice::<api::LoginResponse>(&res.body)
            .unwrap()
            .token;
        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
    }
}

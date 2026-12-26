/*
 * Copyright (c) 2025 Bastiaan van der Plaat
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
mod consts;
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
        .get("/api/users/:user_id/notes", users_notes)
        .post("/api/users/:user_id/notes", users_notes_create)
        .put("/api/users/:user_id/notes/reorder", users_notes_reorder)
        .get("/api/users/:user_id/notes/pinned", users_notes_pinned)
        .put(
            "/api/users/:user_id/notes/pinned/reorder",
            users_notes_pinned_reorder,
        )
        .get("/api/users/:user_id/notes/archived", users_notes_archived)
        .put(
            "/api/users/:user_id/notes/archived/reorder",
            users_notes_archived_reorder,
        )
        .get("/api/users/:user_id/notes/trashed", users_notes_trashed)
        .delete(
            "/api/users/:user_id/notes/trashed/clear",
            users_notes_trashed_clear,
        )
        // Notes
        .get("/api/notes", notes_index)
        .post("/api/notes", notes_create)
        .get("/api/notes/:note_id", notes_show)
        .put("/api/notes/:note_id", notes_update)
        .delete("/api/notes/:note_id", notes_delete)
        // Imports
        .post("/api/imports/google-keep", imports_google_keep)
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
        println!("plaatnotes v{}", env!("CARGO_PKG_VERSION"));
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

    if args.subcommand == Subcommand::ImportGoogleKeep {
        let path = args.path.unwrap_or_else(|| {
            eprintln!("Usage: plaatnotes import-google-keep <path> --email <email>");
            exit(1);
        });
        let email = args.email.unwrap_or_else(|| {
            eprintln!("Error: --email <email> is required for import-google-keep");
            exit(1);
        });
        imports::google_keep::run(&path, &email, &context)
            .unwrap_or_else(|error| panic!("Google Keep import failed: {error}"));
        return;
    }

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
        let ctx = Context::with_test_database().unwrap();
        let forgot = r#"{"email":"test@example.com"}"#;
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

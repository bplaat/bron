/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;

use small_web_framework::RouterBuilderExt;
use small_web_framework::prelude::*;

use crate::context::Context;
use crate::controllers::{home, posts_create, posts_delete, posts_index, posts_show, posts_update};

#[allow(dead_code)]
mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod context;
mod controllers;
mod models;

fn router(ctx: Context) -> Router<Context> {
    RouterBuilder::with(ctx)
        .log_requests()
        .security_headers()
        .auth_optional()
        .get("/api", home)
        .guest_routes()
        .get("/api/posts", posts_index)
        .get("/api/posts/:post_id", posts_show)
        .auth_required()
        .user_routes()
        .post("/api/posts", posts_create)
        .put("/api/posts/:post_id", posts_update)
        .delete("/api/posts/:post_id", posts_delete)
        .build()
}

fn main() {
    simple_logger::init().expect("Failed to init logger");
    _ = dotenvy::from_path(".env");

    let database_path = env::var("DATABASE_PATH").unwrap_or_else(|_| "database.db".to_string());
    let context = Context::with_database(&database_path).expect("Can't open/create database");
    small_web_framework::serve(small_web_framework::bind(false), router(context));
}

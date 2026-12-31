/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::process::ExitCode;

use small_web_framework::RouterBuilderExt;
use small_web_framework::prelude::*;

use crate::context::Context;
use crate::controllers::{home, posts_create, posts_delete, posts_index, posts_show, posts_update};

#[allow(dead_code)]
mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod commands;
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

fn main() -> ExitCode {
    small_web_framework::commands::cli("example-blog-api", env!("CARGO_PKG_VERSION"))
        .commands(commands::all())
        .run()
}

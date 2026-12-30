/*
 * Copyright (c) 2023-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;

use small_web_framework::RouterBuilderExt;
use small_web_framework::prelude::*;

use crate::context::Context;
use crate::controllers::{
    home, persons_create, persons_delete, persons_index, persons_show, persons_update,
};

#[allow(dead_code)]
mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
mod context;
mod controllers;
mod models;
mod validators;

fn router(ctx: Context) -> Router<Context> {
    RouterBuilder::with(ctx)
        .log_requests()
        .cors("*")
        .get("/api", home)
        .get("/api/persons", persons_index)
        .post("/api/persons", persons_create)
        .get("/api/persons/:person_id", persons_show)
        .put("/api/persons/:person_id", persons_update)
        .delete("/api/persons/:person_id", persons_delete)
        .build()
}

fn main() {
    // A CGI script answers on stdout, so it doesn't log
    let is_cgi = small_web_framework::is_cgi();
    if !is_cgi {
        simple_logger::init().expect("Failed to init logger");
    }
    _ = dotenvy::from_path(".env");

    let database_path = env::var("DATABASE_PATH").unwrap_or_else(|_| "database.db".to_string());
    let context = Context::with_database(&database_path).expect("Can't open/create database");
    if is_cgi {
        small_web_framework::serve_cgi(router(context));
    } else {
        small_web_framework::serve(small_web_framework::bind(false), router(context));
    }
}

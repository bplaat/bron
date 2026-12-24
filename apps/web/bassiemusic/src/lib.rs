/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The self-hosted server of BassieMusic: the shared library with users, their sessions and the
//! sync of other apps. See docs/architecture.md.

use small_web_framework::prelude::*;

use crate::context::Context;
use crate::controllers::sync::*;
use crate::controllers::*;

pub mod context;
mod controllers;
pub mod e2e;
mod layers;
pub mod media_token;
pub mod tasks;
#[cfg(test)]
mod test_utils;

/// The tables of the shared library with those of the users
pub const TABLES: &str = concat!(
    include_str!("../../bassiemusic-shared/src/tables.sql"),
    include_str!("users.sql")
);

/// The routes of the API and web app
pub fn router(ctx: Context) -> Router<Context> {
    let origin = ctx.auth.server_origin.clone();
    let router = RouterBuilder::with(ctx)
        .log_requests()
        .cors(origin)
        .security_headers()
        .auth_optional()
        // Guest routes
        .get("/api", home)
        .guest_routes()
        // These also accept a media token
        .get("/api/tracks/:track_id/file", tracks_file)
        .get("/api/covers/:cover_id", covers_show)
        .pre_layer(layers::spa_pre_layer)
        // Authed routes
        .auth_required()
        .pre_layer(layers::library_user_pre_layer)
        .user_routes();
    let router = bassiemusic_shared::routes(router, |ctx| &ctx.library);
    bassiemusic_shared::server_routes(router, |ctx| &ctx.library)
        .get("/api/info", info)
        .get("/api/media-token", media_token_show)
        // Sync
        .get("/api/sync/library", sync_library)
        .post("/api/users/:user_id/sync", users_sync)
        .build()
}

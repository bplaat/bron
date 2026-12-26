/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The self-hosted server of BassieMusic: the shared library with users, their sessions and the
//! sync of other apps. See docs/architecture.md.

use small_router::RouterBuilder;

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
pub fn router(ctx: Context) -> RouterBuilder<Context> {
    // Guest routes
    let router = RouterBuilder::<Context>::with(ctx)
        .error(layers::error_handler)
        .pre_layer(layers::log_pre_layer)
        .pre_layer(layers::cors_pre_layer)
        .post_layer(layers::cors_post_layer)
        .post_layer(layers::security_headers_post_layer)
        .pre_layer(small_auth::auth_optional_pre_layer)
        .get("/api", home);
    let router = small_auth::guest_routes(router)
        // These also accept a media token
        .get("/api/tracks/:track_id/file", tracks_file)
        .get("/api/covers/:cover_id", covers_show)
        .pre_layer(layers::spa_file_server_pre_layer);

    // Authed routes
    let router = router
        .pre_layer(small_auth::auth_required_pre_layer)
        .pre_layer(layers::library_user_pre_layer);
    bassiemusic_shared::routes(small_auth::user_routes(router), |ctx| &ctx.library)
        .get("/api/info", info)
        .get("/api/media-token", media_token_show)
        // Sync
        .get("/api/sync/library", sync_library)
        .post("/api/users/:user_id/sync", users_sync)
}

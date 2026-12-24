/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The music library of BassieMusic, which the server and the desktop app are built on: it reads the
//! files, scans the music folder, keeps the library in a database, merges the changes of other
//! devices and answers the requests of the web app. See docs/architecture.md of the server.

use small_http::{Request, Response};
use small_router::RouterBuilder;

use crate::context::Context;
use crate::controllers::library::*;
use crate::controllers::playlists::*;
use crate::controllers::user_data::*;

/// The bodies of the API, see openapi.yaml of the server
#[allow(dead_code, missing_docs)]
pub mod api {
    include!(concat!(env!("OUT_DIR"), "/api.rs"));
}
pub mod context;
pub mod controllers;
pub mod covers;
pub mod database;
mod file_name;
pub mod library;
pub mod metadata;
pub mod models;
mod queries;
pub mod samples;
pub mod scanner;
pub mod spotify_import;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
pub mod text;
mod thumbnail;
pub mod user_data;
pub mod web;

type Handler = fn(&Request, &Context) -> anyhow::Result<Response>;

/// A handler of the library for the context of an app
fn with_context<T>(
    context: fn(&T) -> &Context,
    handler: Handler,
) -> impl Fn(&Request, &T) -> anyhow::Result<Response> {
    move |req: &Request, ctx: &T| handler(req, context(ctx))
}

/// Add the routes of the library, which need a user in the context
pub fn routes<T: Clone + Send + Sync + 'static>(
    router: RouterBuilder<T>,
    context: fn(&T) -> &Context,
) -> RouterBuilder<T> {
    let on = |handler: Handler| with_context(context, handler);
    router
        // Library
        .get("/api/home", on(library_home))
        .get("/api/search", on(search))
        .get("/api/artists", on(artists_index))
        .get("/api/artists/:artist_id", on(artists_show))
        .get("/api/albums", on(albums_index))
        .get("/api/albums/:album_id", on(albums_show))
        .get("/api/tracks", on(tracks_index))
        .get("/api/tracks/:track_id", on(tracks_show))
        .get("/api/genres", on(genres_index))
        .get("/api/genres/:genre_id", on(genres_show))
        .get("/api/library", on(library_show))
        .post("/api/library/scan", on(library_scan))
        .delete("/api/library/missing", on(library_missing_delete))
        // Playlists
        .get("/api/playlists", on(playlists_index))
        .post("/api/playlists", on(playlists_create))
        .get("/api/playlists/:playlist_id", on(playlists_show))
        .put("/api/playlists/:playlist_id", on(playlists_update))
        .delete("/api/playlists/:playlist_id", on(playlists_delete))
        .post(
            "/api/playlists/:playlist_id/tracks",
            on(playlists_add_tracks),
        )
        // User data
        .put("/api/users/:user_id/likes", on(users_likes_update))
        .get("/api/users/:user_id/plays", on(users_plays))
        .post("/api/users/:user_id/plays", on(users_plays_create))
}

/// Add the routes of what only the server does in the background: the catalog and the imports
pub fn server_routes<T: Clone + Send + Sync + 'static>(
    router: RouterBuilder<T>,
    context: fn(&T) -> &Context,
) -> RouterBuilder<T> {
    let on = |handler: Handler| with_context(context, handler);
    router
        .delete("/api/library/catalog", on(library_catalog_delete))
        .get(
            "/api/users/:user_id/spotify-import",
            on(users_spotify_import_show),
        )
        .post(
            "/api/users/:user_id/spotify-import",
            on(users_spotify_import),
        )
}

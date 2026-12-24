/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A library and API client for tests, also for those of the server and desktop app.

#![allow(clippy::unwrap_used)]

use std::fs;

use small_http::{Request, Response};
use small_router::{Router, RouterBuilder};
use tempfile::TempDir;
use uuid::Uuid;

use crate::context::{Context, User};
use crate::controllers::media::{covers_show, tracks_file};
use crate::database::{self, TABLES};
use crate::samples::mp3;

// MARK: Library
/// A context with its own music folder
pub struct TestLibrary {
    /// The folder with the music and data folders
    pub folder: TempDir,
    /// The context of the library
    pub ctx: Context,
}

impl Default for TestLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl TestLibrary {
    /// An empty library
    pub fn new() -> Self {
        Self::with_tables(TABLES)
    }

    /// An empty library in a database with more tables
    pub fn with_tables(tables: &'static str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("music")).unwrap();
        let database = database::open_memory(tables).unwrap();
        let ctx = Context::new(database, folder.path().join("music"), folder.path());
        Self { folder, ctx }
    }

    /// A scanned library with two albums of two artists
    pub fn with_music() -> Self {
        Self::new().add_music()
    }

    /// Add two albums of two artists
    pub fn add_music(self) -> Self {
        for (artist, album, track, title) in [
            ("Alpha", "First", 1, "One"),
            ("Alpha", "First", 2, "Two"),
            ("Beta", "Second", 1, "Three"),
        ] {
            self.write_track(
                &format!("{artist}/{track}.mp3"),
                artist,
                album,
                track,
                title,
            );
        }
        self.scan();
        self
    }

    /// Write a file in the music folder
    pub fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        let path = self.ctx.music_path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    /// Write an MP3 file with tags
    pub fn write_track(&self, path: &str, artist: &str, album: &str, track: u32, title: &str) {
        let track = track.to_string();
        let tags = [
            ("TPE1", artist),
            ("TALB", album),
            ("TRCK", &track),
            ("TIT2", title),
        ];
        self.write(path, mp3(&tags, None));
    }

    /// Move a file in the music folder
    pub fn rename(&self, from: &str, to: &str) {
        let folder = self.ctx.music_path();
        let to = folder.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(folder.join(from), to).unwrap();
    }

    /// Delete a file in the music folder
    pub fn remove(&self, path: &str) {
        fs::remove_file(self.ctx.music_path().join(path)).unwrap();
    }

    /// Find the changes in the music folder
    pub fn scan(&self) {
        self.ctx.scan(false).unwrap();
    }

    /// The id of the row with a title or name
    pub fn id(&self, table: &str, name: &str) -> Uuid {
        let column = if table == "artists" { "name" } else { "title" };
        self.ctx
            .database
            .query_some(
                format!("SELECT id FROM {table} WHERE {column} = ?"),
                name.to_string(),
            )
            .unwrap()
    }

    /// The number that a query gives
    pub fn count(&self, query: &str) -> i64 {
        self.ctx.database.query_some(query, ()).unwrap()
    }

    /// The revision of the last change
    pub fn revision(&self) -> i64 {
        self.count("SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'revision'")
    }
}

// MARK: Client
/// Sends requests to the API as a user
pub trait TestClient {
    /// Send a request
    fn send(&self, req: Request) -> Response;

    /// Get a path of the API
    fn get(&self, path: &str) -> Response {
        self.send(Request::get(format!("http://localhost/api{path}")))
    }

    /// Delete a path of the API
    fn delete(&self, path: &str) -> Response {
        self.send(Request::delete(format!("http://localhost/api{path}")))
    }

    /// Put JSON to a path of the API
    fn put(&self, path: &str, body: &serde_json::Value) -> Response {
        self.json(Request::put(format!("http://localhost/api{path}")), body)
    }

    /// Post JSON to a path of the API
    fn post(&self, path: &str, body: &serde_json::Value) -> Response {
        self.json(Request::post(format!("http://localhost/api{path}")), body)
    }

    /// Send a request with a JSON body
    fn json(&self, req: Request, body: &serde_json::Value) -> Response {
        self.send(
            req.header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }
}

/// A new user of the library without the server or desktop app around it
pub struct Client {
    router: Router<Context>,
    /// The user of the requests
    pub user: User,
}

impl Client {
    /// A normal user
    pub fn new(ctx: &Context) -> Self {
        Self::with_user(ctx, false)
    }

    /// An admin
    pub fn admin(ctx: &Context) -> Self {
        Self::with_user(ctx, true)
    }

    fn with_user(ctx: &Context, is_admin: bool) -> Self {
        let user = User {
            id: Uuid::now_v7(),
            is_admin,
        };
        let mut ctx = ctx.clone();
        ctx.user = user;
        let router = RouterBuilder::with(ctx)
            .get("/api/tracks/:track_id/file", tracks_file)
            .get("/api/covers/:cover_id", covers_show);
        Self {
            router: crate::server_routes(crate::routes(router, |ctx| ctx), |ctx| ctx).build(),
            user,
        }
    }
}

impl TestClient for Client {
    fn send(&self, req: Request) -> Response {
        self.router.handle(&req)
    }
}

/// The JSON body of a response
pub fn json(res: &Response) -> serde_json::Value {
    serde_json::from_slice(&res.body).unwrap()
}

/// The body of a response, also when it is streamed
pub fn body(res: &mut Response) -> Vec<u8> {
    res.read_stream().unwrap();
    res.body.clone()
}

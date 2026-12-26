/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Tests of the app with a server that runs in the same process.

use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{fs, thread};

use bassiemusic::context::AUTH_OPTIONS;
use bassiemusic_shared::context::Context;
use bassiemusic_shared::database::{all, change, find, first, open_memory};
use bassiemusic_shared::models::{Album, ItemType, Playlist, Track};
use bassiemusic_shared::samples::{cover, mp3};
use bassiemusic_shared::user_data::{
    Like, Play, playlist_track_ids, save_like, save_playlist, save_plays,
};
use bsql::Connection;
use jiff::Timestamp;
use serde_json::{Value, json};
use small_auth::{Auth, User, password_hash};
use small_http::{Method, Request, Response, Status};
use tempfile::TempDir;
use uuid::Uuid;

use crate::desktop::{Desktop, Options, TABLES};
use crate::secrets::{MemorySecrets, Secrets};
use crate::settings;

const EMAIL: &str = "test@example.com";
const PASSWORD: &str = "password";
const COUNT_LIKES: &str = "SELECT COUNT(*) FROM likes WHERE liked = 1";
const COUNT_PLAYS: &str = "SELECT COUNT(*) FROM plays";

// MARK: Library
/// The music folder and database of the server or the app
trait Library {
    fn ctx(&self) -> &Context;
    fn user_id(&self) -> Uuid;

    fn db(&self) -> &Connection {
        &self.ctx().database
    }

    fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        let path = self.ctx().music_path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    /// Write a track with its title as file name
    fn write_track(&self, artist: &str, album: &str, title: &str) {
        self.write(&format!("{title}.mp3"), track_file(artist, album, title));
    }

    fn exists(&self, path: &str) -> bool {
        self.ctx().music_path().join(path).exists()
    }

    fn scan(&self) {
        self.ctx().scan(false).unwrap();
    }

    fn count(&self, query: &str) -> i64 {
        self.db().query_some(query, ()).unwrap()
    }

    fn track(&self, title: &str) -> Track {
        let query = "SELECT id FROM tracks WHERE title = ?";
        let id = first(self.db(), query, title.to_string()).unwrap().unwrap();
        find(self.db(), id).unwrap().unwrap()
    }

    fn titles(&self, playlist_id: Uuid) -> Vec<String> {
        let ids = playlist_track_ids(self.db(), playlist_id).unwrap();
        ids.into_iter()
            .map(|id| find::<Track>(self.db(), id).unwrap().unwrap().title)
            .collect()
    }

    fn like(&self, item_type: ItemType, item_id: Uuid, liked: bool) {
        change(self.db(), |db, revisions| {
            let like = Like {
                item_type,
                item_id,
                liked,
                updated_at: revisions.now,
            };
            save_like(db, revisions, self.user_id(), like)
        })
        .unwrap();
    }

    fn play(&self, title: &str) {
        let play = Play {
            id: Uuid::now_v7(),
            track_id: self.track(title).id,
            played_at: Timestamp::now(),
        };
        change(self.db(), |db, revisions| {
            save_plays(db, revisions, self.user_id(), vec![play])
        })
        .unwrap();
    }

    /// Save a playlist, later than every change before it
    fn save_playlist(&self, id: Uuid, titles: &[&str]) {
        self.db()
            .execute("UPDATE playlists SET updated_at = updated_at - 60", ())
            .unwrap();
        let ids = titles
            .iter()
            .map(|title| self.track(title).id)
            .collect::<Vec<_>>();
        change(self.db(), |db, revisions| {
            let playlist = Playlist {
                id,
                user_id: self.user_id(),
                name: "Mix".to_string(),
                public: false,
                revision: 0,
                created_at: revisions.now,
                updated_at: revisions.now,
            };
            save_playlist(db, revisions, playlist, Some(&ids))
        })
        .unwrap();
    }
}

fn track_file(artist: &str, album: &str, title: &str) -> Vec<u8> {
    mp3(&[("TPE1", artist), ("TALB", album), ("TIT2", title)], None)
}

// MARK: Server
/// The Range header and status of a request for a file
type FileRequest = (Option<String>, Status);

/// A BassieMusic server on a real port
struct TestServer {
    _folder: TempDir,
    ctx: Context,
    auth: Auth,
    user_id: Uuid,
    url: String,
    offline: Arc<AtomicBool>,
    file_requests: Arc<Mutex<Vec<FileRequest>>>,
}

impl Library for TestServer {
    fn ctx(&self) -> &Context {
        &self.ctx
    }

    fn user_id(&self) -> Uuid {
        self.user_id
    }
}

impl TestServer {
    /// A server with the tracks One and Two of Alpha and Three of Beta
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let database = open_memory(bassiemusic::TABLES).unwrap();
        let auth = Auth::new(AUTH_OPTIONS, database.clone());
        let user = User {
            first_name: "Test".to_string(),
            last_name: "User".to_string(),
            email: EMAIL.to_string(),
            password: password_hash(PASSWORD),
            ..Default::default()
        };
        let user_id = user.id;
        auth.insert_user(user).unwrap();
        let ctx = Context::new(database, folder.path().join("music"), folder.path());

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let offline = Arc::new(AtomicBool::new(false));
        let file_requests = Arc::new(Mutex::new(Vec::new()));
        let router = bassiemusic::router(bassiemusic::context::Context::new(
            auth.clone(),
            ctx.clone(),
        ))
        .build();
        let (is_offline, log) = (offline.clone(), file_requests.clone());
        thread::spawn(move || {
            small_http::serve(listener, move |req| {
                if is_offline.load(Ordering::Relaxed) {
                    return Response::with_status(Status::ServiceUnavailable);
                }
                let res = router.handle(req);
                if req.url.path().ends_with("/file") {
                    let range = req.headers.get("Range").map(ToString::to_string);
                    log.lock().unwrap().push((range, res.status));
                }
                res
            });
        });

        let server = Self {
            _folder: folder,
            ctx,
            auth,
            user_id,
            url,
            offline,
            file_requests,
        };
        server.write_track("Alpha", "First", "One");
        server.write_track("Alpha", "First", "Two");
        server.write_track("Beta", "Second", "Three");
        server.scan();
        server
    }

    fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::Relaxed);
    }

    /// The requests for files since the last time
    fn take_file_requests(&self) -> Vec<FileRequest> {
        std::mem::take(&mut *self.file_requests.lock().unwrap())
    }
}

// MARK: App
/// The secrets that are still there after a restart of the app
#[derive(Clone, Default)]
struct SharedSecrets(Arc<MemorySecrets>);

impl Secrets for SharedSecrets {
    fn get(&self, account: &str) -> Option<String> {
        self.0.get(account)
    }

    fn set(&self, account: &str, secret: Option<&str>) {
        self.0.set(account, secret);
    }
}

struct TestApp {
    folder: TempDir,
    secrets: SharedSecrets,
    desktop: Arc<Desktop>,
}

impl Library for TestApp {
    fn ctx(&self) -> &Context {
        &self.desktop.library
    }

    fn user_id(&self) -> Uuid {
        self.desktop.library.user.id
    }
}

impl TestApp {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("music")).unwrap();
        let secrets = SharedSecrets::default();
        let desktop = Self::open(open_memory(TABLES).unwrap(), &folder, &secrets);
        Self {
            folder,
            secrets,
            desktop,
        }
    }

    /// An app that is logged in and synced
    fn with_server(server: &TestServer) -> Self {
        let app = Self::new();
        app.log_in(server);
        app
    }

    fn open(database: Connection, folder: &TempDir, secrets: &SharedSecrets) -> Arc<Desktop> {
        let options = Options {
            data_path: folder.path().join("data"),
            music_path: folder.path().join("music"),
            secrets: Box::new(secrets.clone()),
            pick_folder: Box::new(|| {}),
            open_url: Box::new(|_| {}),
        };
        Arc::new(Desktop::new(database, options).unwrap())
    }

    /// Close the app and start it again
    fn restart(&mut self) {
        self.desktop = Self::open(self.db().clone(), &self.folder, &self.secrets);
    }

    fn send(&self, req: Request) -> Response {
        self.desktop.handle(&self.desktop.router(), &req)
    }

    fn json(&self, method: Method, path: &str, body: &Value) -> Response {
        let url = format!("app://localhost/api{path}");
        self.send(
            Request::with_method_and_url(method, url)
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }

    fn state(&self) -> Value {
        body(&self.json(Method::Get, "/desktop", &Value::Null))
    }

    fn log_in(&self, server: &TestServer) {
        let res = self.login_response(&server.url, PASSWORD);
        assert_eq!(res.status, Status::Ok);
        self.sync();
    }

    fn login_response(&self, url: &str, password: &str) -> Response {
        let body = json!({ "url": url, "email": EMAIL, "password": password });
        self.json(Method::Post, "/desktop/server", &body)
    }

    fn log_out(&self) {
        let res = self.json(Method::Delete, "/desktop/server", &Value::Null);
        assert_eq!(res.status, Status::Ok);
        assert_eq!(body(&res)["server"], Value::Null);
    }

    fn sync(&self) {
        self.desktop.sync_now().unwrap();
    }

    fn pin(&self, item_type: &str, id: Option<Uuid>, pinned: bool) {
        let body = json!({ "itemType": item_type, "itemId": id, "pinned": pinned });
        let res = self.json(Method::Put, "/desktop/pins", &body);
        assert_eq!(res.status, Status::Ok);
    }

    /// Download until there is nothing to do
    fn download(&self) {
        self.desktop.downloads.set_scanned(true);
        while self.desktop.download_next() {}
    }
}

fn body(res: &Response) -> Value {
    serde_json::from_slice(&res.body).unwrap()
}

const FIRST: &str = "Alpha/First/Alpha - First - One.mp3";

// MARK: App tests
#[test]
fn test_app_is_a_local_player() {
    let app = TestApp::new();
    app.write_track("Alpha", "First", "One");
    app.scan();
    app.sync();
    let state = app.state();
    assert_eq!(state["server"], Value::Null);
    assert_eq!(state["totalDownloads"], 0);
    assert_eq!(state["error"], Value::Null);
    let album = first::<Uuid>(app.db(), "SELECT id FROM albums", ()).unwrap();
    app.like(ItemType::Album, album.unwrap(), true);
    assert_eq!(app.count(COUNT_LIKES), 1);
}

#[test]
fn test_page_and_library_requests() {
    let app = TestApp::new();
    app.write_track("Alpha", "First", "One");
    app.scan();
    let res = app.send(Request::get("app://localhost/albums"));
    assert_eq!(res.headers.get("Content-Type"), Some("text/html"));
    assert!(res.headers.get("Content-Security-Policy").is_some());

    // The local user can change everything
    let user = Uuid::nil();
    let track_id = app.track("One").id;
    let like = json!({ "itemType": "track", "itemId": track_id, "liked": true });
    let res = app.json(Method::Put, &format!("/users/{user}/likes"), &like);
    assert_eq!(res.status, Status::NoContent);
    let playlist = json!({ "name": "Mix", "public": false, "trackIds": [track_id] });
    let res = app.json(Method::Post, "/playlists", &playlist);
    assert_eq!(body(&res)["userId"], user.to_string());
    let res = app.json(Method::Get, "/albums", &Value::Null);
    assert_eq!(body(&res)["data"][0]["title"], "First");
    let res = app.json(Method::Delete, "/library/missing", &Value::Null);
    assert_eq!(res.status, Status::NoContent);
}

#[test]
fn test_file_is_sent_in_parts() {
    let app = TestApp::new();
    let mut file = track_file("Alpha", "First", "One");
    file.resize(3 * 1024 * 1024, 0);
    app.write("One.mp3", &file);
    app.scan();
    let url = format!("app://localhost/api/tracks/{}/file", app.track("One").id);
    let mut res = app.send(Request::get(&url).header("Range", "bytes=100-"));
    res.read_stream().unwrap();
    assert_eq!(res.status, Status::PartialContent);
    assert!(res.body == file[100..100 + 1024 * 1024]);
    let mut res = app.send(Request::get(&url));
    res.read_stream().unwrap();
    assert!(res.status == Status::Ok && res.body == file);
}

#[test]
fn test_use_folder() {
    let app = TestApp::new();
    let res = app.json(Method::Post, "/desktop/folder", &Value::Null);
    assert_eq!(res.status, Status::Accepted);
    let other = app.folder.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("One.mp3"), track_file("Alpha", "First", "One")).unwrap();
    app.desktop.use_folder(other.clone()).unwrap();
    while app.count("SELECT COUNT(*) FROM tracks") == 0 {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.state()["folder"], other.display().to_string());
    let folder = settings::get::<PathBuf>(app.db(), settings::MUSIC_PATH);
    assert_eq!(folder.unwrap(), Some(other));
}

#[test]
fn test_other_folder() {
    let server = TestServer::new();
    let app = TestApp::new();
    app.write_track("Gamma", "Own", "Local");
    app.scan();
    app.log_in(&server);
    app.pin("library", None, true);
    app.download();
    app.like(ItemType::Track, app.track("Local").id, true);
    let other = app.folder.path().join("other");
    fs::create_dir(&other).unwrap();

    app.desktop.set_folder(other).unwrap();
    // The files stay in the old folder
    assert!(app.folder.path().join("music").join(FIRST).is_file());
    assert!(app.folder.path().join("music/Local.mp3").is_file());
    let local = app.track("Local");
    assert!(local.missing_at.is_some());
    let track = app.track("One");
    assert_eq!((track.path, track.downloaded), (None, false));

    // Moving the file to the new folder gives it back with its like
    app.write_track("Gamma", "Own", "Local");
    app.scan();
    assert_eq!(app.track("Local").id, local.id);
    assert!(app.track("Local").missing_at.is_none());
    assert_eq!(app.count(COUNT_LIKES), 1);
}

// MARK: Login tests
#[test]
fn test_login_errors() {
    let server = TestServer::new();
    let app = TestApp::new();
    let res = app.login_response("http://music.example.com", PASSWORD);
    assert_eq!(res.status, Status::BadRequest);
    assert!(body(&res)["url"].is_array());
    let res = app.login_response(&server.url, "wrong password");
    assert_eq!(res.status, Status::Unauthorized);
    server.set_offline(true);
    let res = app.login_response(&server.url, PASSWORD);
    assert_eq!(res.status, Status::BadGateway);
    assert_eq!(app.state()["server"], Value::Null);
}

#[test]
fn test_password_is_only_sent_to_bassiemusic() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let has_password = Arc::new(AtomicBool::new(false));
    let seen = has_password.clone();
    thread::spawn(move || {
        small_http::serve(listener, move |req| {
            seen.fetch_or(req.method == Method::Post, Ordering::Relaxed);
            Response::with_body("Another website")
        });
    });
    let res = TestApp::new().login_response(&url, PASSWORD);
    assert_eq!(res.status, Status::BadGateway);
    assert!(!has_password.load(Ordering::Relaxed));
}

#[test]
fn test_server_config() {
    let server = TestServer::new();
    let app = TestApp::new();
    let config = |url: &str| {
        app.send(Request::get(format!(
            "app://localhost/api/desktop/server/config?url={url}"
        )))
    };
    let res = config(&format!("{}/login", server.url));
    assert_eq!(res.status, Status::Ok);
    let config_body = body(&res);
    assert_eq!(config_body["url"], server.url);
    assert_eq!(config_body["passwordEnabled"], true);
    assert_eq!(config_body["oidcName"], Value::Null);
    assert_eq!(
        config("http://music.example.com").status,
        Status::BadRequest
    );
    server.set_offline(true);
    assert_eq!(config(&server.url).status, Status::BadGateway);
}

#[test]
fn test_oidc_login_waits_for_the_browser() {
    let server = TestServer::new();
    let app = TestApp::new();
    let res = app.json(
        Method::Post,
        "/desktop/server/oidc",
        &json!({ "url": server.url }),
    );
    assert_eq!(res.status, Status::Ok);
    let authorize_url = body(&res)["authorizeUrl"].as_str().unwrap().to_string();
    let prefix = format!("{}/api/auth/oidc/authorize?appChallenge=", server.url);
    assert!(authorize_url.starts_with(&prefix), "{authorize_url}");
    assert_eq!(app.state()["oidcLogin"], "waiting");

    // Other requests of the browser are ignored, a code that the server doesn't know fails
    let port = authorize_url.rsplit_once("appPort=").unwrap().1;
    let browser = |path: &str| {
        Request::get(format!("http://127.0.0.1:{port}{path}"))
            .fetch()
            .unwrap()
            .status
    };
    assert_eq!(browser("/favicon.ico"), Status::NotFound);
    assert_eq!(app.state()["oidcLogin"], "waiting");
    assert_eq!(browser("/oidc?code=unknown"), Status::Ok);
    let mut state = app.state();
    for _ in 0..100 {
        if state["oidcLogin"] != "waiting" {
            break;
        }
        thread::sleep(Duration::from_millis(20));
        state = app.state();
    }
    assert_eq!(state["oidcLogin"], "failed");
    assert_eq!(state["server"], Value::Null);

    // A login with a password ends the OIDC login
    app.json(
        Method::Post,
        "/desktop/server/oidc",
        &json!({ "url": server.url }),
    );
    app.log_in(&server);
    assert_eq!(app.state()["oidcLogin"], Value::Null);
    assert_eq!(app.state()["server"]["loggedIn"], true);
}

#[test]
fn test_token_is_only_in_the_secrets() {
    let server = TestServer::new();
    let mut app = TestApp::with_server(&server);
    let token = app.secrets.get(&format!("{} {EMAIL}", server.url)).unwrap();
    let settings = all::<String>(app.db(), "SELECT value FROM settings", ()).unwrap();
    assert!(!settings.contains(&token));
    app.restart();
    app.sync();
    assert_eq!(app.state()["server"]["loggedIn"], true);
    assert_eq!(app.state()["server"]["online"], true);
}

#[test]
fn test_ended_session_keeps_everything() {
    let server = TestServer::new();
    let mut app = TestApp::with_server(&server);
    app.pin("library", None, true);
    app.download();
    server.db().execute("DELETE FROM sessions", ()).unwrap();
    app.desktop.start_sync();
    app.restart();
    let state = app.state();
    assert_eq!(state["server"]["loggedIn"], false);
    assert_eq!(state["server"]["online"], false);
    assert_eq!(state["server"]["url"], server.url);
    assert_eq!(state["server"]["email"], EMAIL);
    assert_eq!(state["error"], Value::Null);
    assert_eq!(state["downloadedFiles"], 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks WHERE remote = 1"), 3);

    // Changes since then are sent after the new login
    app.like(ItemType::Track, app.track("One").id, true);
    app.log_in(&server);
    assert_eq!(server.count(COUNT_LIKES), 1);
    assert_eq!(app.state()["downloadedFiles"], 3);
}

#[test]
fn test_spotify_secret_is_only_in_the_secrets() {
    let mut app = TestApp::new();
    let res = app.json(
        Method::Put,
        "/desktop/spotify",
        &json!({ "clientId": " ", "clientSecret": "secret" }),
    );
    assert_eq!(res.status, Status::BadRequest);
    assert!(body(&res)["client_id"].is_array());

    let credentials = json!({ "clientId": "id", "clientSecret": "spotify secret" });
    let res = app.json(Method::Put, "/desktop/spotify", &credentials);
    assert_eq!(res.status, Status::Ok);
    assert_eq!(body(&res)["spotifyClientId"], "id");
    assert_eq!(
        app.secrets.get("spotify").as_deref(),
        Some("spotify secret")
    );
    let settings = all::<String>(app.db(), "SELECT value FROM settings", ()).unwrap();
    assert!(
        !settings
            .iter()
            .any(|value| value.contains("spotify secret"))
    );
    app.restart();
    assert_eq!(app.state()["spotifyClientId"], "id");

    let res = app.json(Method::Delete, "/desktop/spotify", &Value::Null);
    assert_eq!(body(&res)["spotifyClientId"], Value::Null);
    assert_eq!(app.secrets.get("spotify"), None);
}

// MARK: Library tests
#[test]
fn test_server_tracks_are_streamed() {
    let server = TestServer::new();
    server.write("cover.jpg", cover([200, 0, 0]).unwrap());
    server.ctx.scan(true).unwrap();
    let app = TestApp::with_server(&server);
    let track = app.track("One");
    assert_eq!(track.id, server.track("One").id);
    assert_eq!((track.remote, track.path), (true, None));

    let path = format!("app://localhost/api/tracks/{}/file", track.id);
    let mut res = app.send(Request::get(&path).header("Range", "bytes=10-19"));
    res.read_stream().unwrap();
    let file = fs::read(server.ctx.music_path().join("One.mp3")).unwrap();
    assert_eq!(res.status, Status::PartialContent);
    assert_eq!(res.headers.get("Content-Type"), Some("audio/mpeg"));
    let range = format!("bytes 10-19/{}", file.len());
    assert_eq!(res.headers.get("Content-Range"), Some(range.as_str()));
    assert_eq!(res.body, file[10..20]);
    let mut res = app.send(Request::get(&path));
    res.read_stream().unwrap();
    assert!(res.status == Status::Ok && res.body == file);
    // The player checks with this whether the track can be played
    let mut res = app.send(Request::head(&path));
    res.read_stream().unwrap();
    assert!(res.status == Status::Ok && res.body.is_empty());

    // A cover comes from the server once
    let album = find::<Album>(app.db(), track.album_id).unwrap().unwrap();
    let cover = format!(
        "app://localhost/api/covers/{}?size=128",
        album.cover_id.unwrap()
    );
    assert_eq!(app.send(Request::get(&cover)).status, Status::Ok);
    server.set_offline(true);
    assert_eq!(app.send(Request::get(&cover)).status, Status::Ok);
    assert_eq!(app.send(Request::get(&path)).status, Status::BadGateway);
    assert_eq!(app.state()["server"]["online"], false);
}

#[test]
fn test_local_tracks_get_the_id_of_the_server() {
    let server = TestServer::new();
    let app = TestApp::new();
    app.write_track("Alpha", "First", "One");
    app.write_track("Gamma", "Own", "Local");
    app.scan();
    let old = app.track("One");
    let artist = "SELECT id FROM artists WHERE name = 'Alpha'";
    let old_artist = first::<Uuid>(app.db(), artist, ()).unwrap().unwrap();
    for (item_type, id) in [
        (ItemType::Track, old.id),
        (ItemType::Album, old.album_id),
        (ItemType::Artist, old_artist),
        (ItemType::Track, app.track("Local").id),
    ] {
        app.like(item_type, id, true);
    }
    app.play("One");
    app.play("Local");
    let playlist = Uuid::now_v7();
    app.save_playlist(playlist, &["Local", "One", "Local"]);

    app.log_in(&server);
    let track = app.track("One");
    let on_server = server.track("One");
    assert_ne!(track.id, old.id);
    assert_eq!(
        (track.id, track.album_id),
        (on_server.id, on_server.album_id)
    );
    assert_eq!(
        (track.path.as_deref(), track.remote),
        (Some("One.mp3"), true)
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 4);
    assert_eq!(app.count("SELECT COUNT(*) FROM albums"), 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM artists"), 3);

    // The user data is still about it
    assert_eq!(app.count(COUNT_LIKES), 4);
    assert_eq!(app.count(COUNT_PLAYS), 2);
    assert_eq!(app.titles(playlist), ["Local", "One", "Local"]);

    // And the server got everything except the local music
    assert_eq!(server.count(COUNT_LIKES), 3);
    assert_eq!(server.count(COUNT_PLAYS), 1);
    assert_eq!(server.titles(playlist), ["One"]);
    assert_eq!(server.count("SELECT COUNT(*) FROM tracks"), 3);
}

#[test]
fn test_other_versions_are_not_merged() {
    let server = TestServer::new();
    server
        .db()
        .execute_script("UPDATE tracks SET duration_ms = duration_ms + 10000")
        .unwrap();
    let app = TestApp::new();
    app.write_track("Alpha", "First", "One");
    app.scan();
    app.log_in(&server);
    let query = "SELECT COUNT(*) FROM tracks WHERE title = 'One'";
    assert_eq!(app.count(query), 2);
    app.sync();
    assert_eq!(app.count(query), 2);
}

#[test]
fn test_library_changes() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    server.write_track("Alpha", "First", "Four");
    fs::remove_file(server.ctx.music_path().join("Three.mp3")).unwrap();
    server.scan();
    server.ctx.forget_missing().unwrap();
    app.sync();
    assert!(app.track("Four").remote);
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM albums"), 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM artists"), 1);

    // Nothing changes when there is nothing new
    let revision = "SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'revision'";
    let revisions = (app.count(revision), server.count(revision));
    app.sync();
    app.sync();
    assert_eq!((app.count(revision), server.count(revision)), revisions);
}

#[test]
fn test_deleted_server_track_with_a_file_stays() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.pin("library", None, true);
    app.download();
    fs::remove_file(server.ctx.music_path().join("One.mp3")).unwrap();
    server.scan();
    server.ctx.forget_missing().unwrap();
    app.sync();
    app.download();
    let track = app.track("One");
    assert_eq!((track.remote, track.downloaded), (false, false));
    assert!(app.exists(FIRST));
}

#[test]
fn test_restored_server_sends_everything_again() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    server
        .db()
        .execute("DELETE FROM tracks WHERE title = 'Three'", ())
        .unwrap();
    settings::set(app.db(), settings::LIBRARY_CURSOR, Some(1_000_000)).unwrap();
    app.sync();
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 2);
}

// MARK: User data tests
#[test]
fn test_user_data_goes_both_ways() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.write_track("Gamma", "Own", "Local");
    app.scan();
    let playlist = Uuid::now_v7();
    server.save_playlist(playlist, &["One", "Two"]);
    server.like(ItemType::Track, server.track("Two").id, true);
    server.play("Two");
    app.sync();
    assert_eq!(app.titles(playlist), ["One", "Two"]);
    assert_eq!((app.count(COUNT_LIKES), app.count(COUNT_PLAYS)), (1, 1));

    // A local track stays at its place and out of the server
    app.save_playlist(playlist, &["One", "Local", "Two"]);
    app.like(ItemType::Track, app.track("Two").id, false);
    app.sync();
    assert_eq!(server.titles(playlist), ["One", "Two"]);
    assert_eq!(server.count(COUNT_LIKES), 0);
    server.save_playlist(playlist, &["Three", "One", "Two"]);
    app.sync();
    assert_eq!(app.titles(playlist), ["Three", "One", "Local", "Two"]);
    app.sync();
    assert_eq!(server.titles(playlist), ["Three", "One", "Two"]);

    // Only local tracks makes it empty on the server
    app.save_playlist(playlist, &["Local"]);
    app.sync();
    assert!(server.titles(playlist).is_empty());
    assert_eq!(app.titles(playlist), ["Local"]);

    app.json(
        Method::Delete,
        &format!("/playlists/{playlist}"),
        &Value::Null,
    );
    app.sync();
    assert_eq!(server.count("SELECT COUNT(*) FROM playlists"), 0);
}

#[test]
fn test_changes_offline_are_sent_later() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    server.set_offline(true);
    app.play("One");
    app.like(ItemType::Track, app.track("One").id, true);
    app.desktop.start_sync();
    assert_eq!(app.state()["server"]["online"], false);
    assert_eq!(app.state()["error"], Value::Null);
    server.set_offline(false);
    app.desktop.start_sync();
    assert_eq!(app.state()["server"]["online"], true);
    assert_eq!(
        (server.count(COUNT_LIKES), server.count(COUNT_PLAYS)),
        (1, 1)
    );
}

#[test]
fn test_playlist_changes_of_two_devices_are_kept() {
    let server = TestServer::new();
    server.write_track("Alpha", "First", "Four");
    server.scan();
    let app = TestApp::with_server(&server);
    let playlist = Uuid::now_v7();
    app.save_playlist(playlist, &["One", "Two"]);
    app.sync();

    // Both add a track and one of them also removes one
    app.save_playlist(playlist, &["One", "Two", "Three"]);
    server.save_playlist(playlist, &["Four", "Two"]);
    app.sync();
    assert_eq!(server.titles(playlist), ["Four", "Two", "Three"]);
    assert_eq!(app.titles(playlist), server.titles(playlist));

    // What came out of it is the start of the next change
    app.save_playlist(playlist, &["Two", "Three"]);
    app.sync();
    assert_eq!(server.titles(playlist), ["Two", "Three"]);
    server.save_playlist(playlist, &["Three"]);
    app.sync();
    assert_eq!(app.titles(playlist), ["Three"]);
}

#[test]
fn test_playlist_stays_when_the_server_is_restored() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    let playlist = Uuid::now_v7();
    app.save_playlist(playlist, &["One", "Two"]);
    app.sync();
    // The backup is from before the last change
    server
        .db()
        .execute("DELETE FROM playlist_tracks WHERE position = 1", ())
        .unwrap();
    settings::set(app.db(), settings::USER_CURSOR, Some(1_000_000)).unwrap();
    app.sync();
    assert_eq!(app.titles(playlist), ["One", "Two"]);
    assert_eq!(server.titles(playlist), ["One", "Two"]);
}

// MARK: Logout tests
#[test]
fn test_logout_and_login() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.write_track("Gamma", "Own", "Local");
    app.scan();
    app.pin("album", Some(app.track("One").album_id), true);
    app.download();
    let mixed = Uuid::now_v7();
    let only_server = Uuid::now_v7();
    app.save_playlist(mixed, &["Three", "Local", "One"]);
    app.save_playlist(only_server, &["Three"]);
    app.like(ItemType::Track, app.track("Three").id, true);

    // The changes that were not sent yet are not lost
    app.log_out();
    assert_eq!(server.titles(mixed), ["Three", "One"]);
    assert_eq!(server.titles(only_server), ["Three"]);
    assert_eq!(server.count(COUNT_LIKES), 1);
    let sessions = "SELECT COUNT(*) FROM sessions WHERE expires_at > unixepoch()";
    assert_eq!(server.count(sessions), 0);
    let secret = format!("{} {EMAIL}", server.url);
    assert_eq!(app.secrets.get(&secret), None);

    // The files stay as local music
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM artists"), 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM pins"), 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM playlists"), 1);
    let track = app.track("One");
    assert_eq!((track.remote, track.downloaded), (false, false));
    app.download();
    app.scan();
    assert!(app.exists(FIRST) && app.exists("Local.mp3"));

    // Everything comes back
    app.log_in(&server);
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 4);
    assert_eq!(app.titles(mixed), ["Local", "Three", "One"]);
    assert_eq!(app.titles(only_server), ["Three"]);
    assert_eq!(server.titles(mixed), ["Three", "One"]);
    assert_eq!(server.count("SELECT COUNT(*) FROM playlists"), 2);
    assert_eq!(app.count(COUNT_LIKES), 1);
}

// MARK: Download tests
#[test]
fn test_pinned_music_is_downloaded() {
    let server = TestServer::new();
    server.write("cover.jpg", cover([200, 0, 0]).unwrap());
    server.ctx.scan(true).unwrap();
    let app = TestApp::with_server(&server);
    let playlist = Uuid::now_v7();
    app.save_playlist(playlist, &["Three"]);
    app.pin("album", Some(app.track("One").album_id), true);
    assert_eq!(app.state()["totalDownloads"], 2);
    app.download();
    let state = app.state();
    assert_eq!(state["downloadedFiles"], 2);
    assert_eq!(state["downloadedBytes"], state["totalBytes"]);
    let track = app.track("One");
    assert_eq!(track.path.as_deref(), Some(FIRST));
    assert!(track.downloaded);
    let file = fs::read(app.ctx().music_path().join(FIRST)).unwrap();
    assert!(file == track_file("Alpha", "First", "One"));
    app.scan();
    app.sync();
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 3);
    assert!(app.track("One").downloaded);

    // The file and its cover are there offline
    server.set_offline(true);
    let album = find::<Album>(app.db(), track.album_id).unwrap().unwrap();
    for path in [
        format!("tracks/{}/file", track.id),
        format!("covers/{}", album.cover_id.unwrap()),
    ] {
        let url = format!("app://localhost/api/{path}");
        assert_eq!(app.send(Request::get(url)).status, Status::Ok, "{path}");
    }
    server.set_offline(false);

    // New music in a pin comes with the next sync
    app.pin("playlist", Some(playlist), true);
    server.write_track("Alpha", "First", "Four");
    server.scan();
    app.sync();
    app.download();
    assert!(app.track("Four").downloaded && app.track("Three").downloaded);

    // Only the music that is not in another pin is deleted
    app.pin("album", Some(track.album_id), false);
    app.download();
    assert!(!app.exists("Alpha"));
    assert!(app.track("One").path.is_none() && app.track("Three").downloaded);
}

#[test]
fn test_download_continues() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    let track = app.track("Three");
    let file = track_file("Beta", "Second", "Three");
    app.pin("album", Some(track.album_id), true);
    app.download();
    let url = format!("app://localhost/api/tracks/{}/file", track.id);
    server.take_file_requests();
    let res = server_etag(&server, track.id);
    app.pin("album", Some(track.album_id), false);
    app.download();
    server.take_file_requests();

    let part = format!("Beta/Second/.{}.part", track.id);
    let part_path = app.ctx().music_path().join(&part);
    let write_part = |data: &[u8], etag: &str| {
        app.write(&part, data);
        app.db()
            .execute(
                "INSERT OR REPLACE INTO parts VALUES (?, ?, ?)",
                (track.id, part_path.display().to_string(), etag.to_string()),
            )
            .unwrap();
    };
    let path = "Beta/Second/Beta - Second - Three.mp3";
    let check = |expected: &[(Option<&str>, Status)]| {
        app.pin("album", Some(track.album_id), true);
        app.download();
        let requests = server.take_file_requests();
        let requests = requests
            .iter()
            .map(|(range, status)| (range.as_deref(), *status))
            .collect::<Vec<_>>();
        assert_eq!(requests, expected);
        assert!(fs::read(app.ctx().music_path().join(path)).unwrap() == file);
        assert!(!app.exists(&part));
        assert_eq!(app.count("SELECT COUNT(*) FROM parts"), 0);
        app.pin("album", Some(track.album_id), false);
        app.download();
        assert!(!app.exists("Beta"), "{url}");
    };

    write_part(&file[..1000], &res);
    check(&[(Some("bytes=1000-"), Status::PartialContent)]);
    // The file on the server changed since then
    write_part(b"something else", "\"old\"");
    check(&[(Some("bytes=14-"), Status::Ok)]);
    // It was complete
    write_part(&file, &res);
    check(&[]);
}

fn server_etag(server: &TestServer, track_id: Uuid) -> String {
    let token = small_auth::random_token();
    server
        .auth
        .insert_session(small_auth::Session {
            user_id: server.user_id,
            token_hash: small_auth::hash_token(&token),
            expires_at: Timestamp::now() + Duration::from_secs(60),
            ..Default::default()
        })
        .unwrap();
    let res = Request::get(format!("{}/api/tracks/{track_id}/file", server.url))
        .header("Authorization", format!("Bearer {token}"))
        .fetch()
        .unwrap();
    res.headers.get("ETag").unwrap().to_string()
}

#[test]
fn test_download_pauses_offline() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.pin("library", None, true);
    server.set_offline(true);
    app.download();
    assert_eq!(app.state()["downloadedFiles"], 0);
    assert_eq!(app.state()["error"], Value::Null);
    server.set_offline(false);
    app.sync();
    app.download();
    assert_eq!(app.state()["downloadedFiles"], 3);
}

#[test]
fn test_changed_file_is_downloaded_again() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.pin("library", None, true);
    app.download();
    let id = app.track("One").id;
    let mut file = track_file("Alpha", "First", "One");
    file.extend([0; 100]);
    server.write("One.mp3", &file);
    server.scan();
    // The server has another file than the last sync told
    app.db()
        .execute(
            "UPDATE tracks SET path = NULL, downloaded = 0 WHERE id = ?",
            id,
        )
        .unwrap();
    fs::remove_file(app.ctx().music_path().join(FIRST)).unwrap();
    app.download();
    assert!(app.state()["error"].is_string());
    assert!(!app.exists(FIRST));

    app.sync();
    app.download();
    assert_eq!(app.track("One").id, id);
    assert!(app.track("One").downloaded);
    assert!(fs::read(app.ctx().music_path().join(FIRST)).unwrap() == file);
    assert_eq!(app.state()["error"], Value::Null);

    // The downloaded file is replaced when the server gets another one
    file.extend([0; 100]);
    server.write("One.mp3", &file);
    server.scan();
    app.sync();
    app.download();
    assert!(fs::read(app.ctx().music_path().join(FIRST)).unwrap() == file);
    assert_eq!(app.count("SELECT COUNT(*) FROM tracks"), 3);
}

#[test]
fn test_files_of_the_user_are_never_touched() {
    let server = TestServer::new();
    let app = TestApp::new();
    app.write_track("Alpha", "First", "Two");
    app.write(FIRST, "not a music file");
    app.scan();
    app.log_in(&server);
    app.pin("library", None, true);
    app.download();
    // The file that is already there is not downloaded and the other one is not overwritten
    assert!(!app.track("Two").downloaded);
    let second = "Alpha/First/Alpha - First - One (2).mp3";
    assert_eq!(app.track("One").path.as_deref(), Some(second));

    // The user edits a download
    let three = "Beta/Second/Beta - Second - Three.mp3";
    app.write(three, "edited by the user");
    app.pin("library", None, false);
    app.download();
    assert!(!app.exists(second));
    assert!(app.exists(FIRST) && app.exists("Two.mp3") && app.exists(three));
    app.log_out();
    assert!(app.exists(FIRST) && app.exists("Two.mp3") && app.exists(three));
}

#[test]
fn test_paths_of_the_server_are_checked() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.pin("album", Some(app.track("Three").album_id), true);
    for name in ["../evil.mp3", "/tmp/bassiemusic-evil.mp3", "a/b.sh"] {
        app.db()
            .execute("UPDATE remote_files SET file_name = ?", name.to_string())
            .unwrap();
        app.desktop.downloads.resume();
        app.download();
        assert!(app.state()["error"].is_string(), "{name}");
        assert_eq!(app.state()["downloadedFiles"], 0);
        assert!(server.take_file_requests().is_empty());
    }
    let files = fs::read_dir(app.ctx().music_path()).unwrap().count();
    assert_eq!(files, 0);
    assert!(!app.folder.path().join("evil.mp3").exists());
}

#[test]
fn test_missing_music_folder_is_reported() {
    let server = TestServer::new();
    let app = TestApp::with_server(&server);
    app.pin("library", None, true);
    app.ctx().set_music_path(PathBuf::from("/does/not/exist"));
    app.download();
    assert!(app.state()["error"].is_string());
    assert!(server.take_file_requests().is_empty());
}

#[test]
fn test_pin_errors() {
    let app = TestApp::new();
    for (item_type, id, status) in [
        ("track", Some(Uuid::now_v7()), Status::BadRequest),
        ("album", None, Status::BadRequest),
        ("album", Some(Uuid::now_v7()), Status::NotFound),
    ] {
        let body = json!({ "itemType": item_type, "itemId": id, "pinned": true });
        let res = app.json(Method::Put, "/desktop/pins", &body);
        assert_eq!(res.status, status, "{item_type}");
    }
}

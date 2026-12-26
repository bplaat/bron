/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Answers the requests of the page, see openapi.yaml of the server.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use bassiemusic_shared::controllers::media::{self, music_file_path};
use bassiemusic_shared::database::find;
use bassiemusic_shared::models::{ItemType, Track};
use bassiemusic_shared::spotify::SpotifyCredentials;
use bassiemusic_shared::{api, web};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use small_http::{Method, Request, Response, Status};
use small_router::{Router, RouterBuilder};
use uuid::Uuid;

use crate::desktop::Desktop;
use crate::server::{LoginResult, ServerError, login, parse_url, server_config};

/// The audio elements of WebKitGTK only play files and what is on a server
const PLAYS_URLS: bool = cfg!(not(any(target_os = "macos", windows)));

/// A webview gets an answer in one piece, so a track goes in parts of this size
const MAX_RANGE: u64 = 1024 * 1024;

const FILE_URL: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const CSP: &str = "default-src 'self'; img-src 'self' data:; media-src 'self' blob: file: http: https:; \
    object-src 'none'; frame-src 'none'; base-uri 'self'; form-action 'self'";

impl Desktop {
    /// The routes of the library with those of the desktop app
    pub(crate) fn router(self: &Arc<Self>) -> Router<Arc<Self>> {
        let router = RouterBuilder::with(self.clone())
            .get("/api/tracks/:track_id/file", tracks_file)
            .get("/api/covers/:cover_id", covers_show)
            .get("/api/desktop", desktop_show)
            .post("/api/desktop/folder", desktop_folder)
            .post("/api/desktop/server", desktop_login)
            .get("/api/desktop/server/config", desktop_server_config)
            .post("/api/desktop/server/oidc", desktop_oidc_login)
            .put("/api/desktop/spotify", desktop_spotify_update)
            .delete("/api/desktop/spotify", desktop_spotify_delete)
            .delete("/api/desktop/server", desktop_logout)
            .get("/api/desktop/tracks/:track_id/url", desktop_track_url)
            .post("/api/desktop/sync", desktop_sync)
            .put("/api/desktop/pins", desktop_pins);
        bassiemusic_shared::routes(router, |desktop| &desktop.library).build()
    }

    /// Answer a request of the page
    pub(crate) fn handle(&self, router: &Router<Arc<Self>>, req: &Request) -> Response {
        let path = req.url.path();
        if !path.starts_with("/api/") {
            return web::response(path).header("Content-Security-Policy", CSP);
        }
        let res = router.handle(req);
        let is_user_data = path.starts_with("/api/playlists") || path.starts_with("/api/users/");
        if is_user_data && !matches!(req.method, Method::Get | Method::Head) {
            self.sync.changed();
            self.downloads.changed();
        }
        // The webview would read the body, which the answer of the server doesn't have
        if req.method == Method::Head {
            return res.body(Vec::new());
        }
        res
    }
}

// MARK: Media
fn tracks_file(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let Some(track) = find_track(req, desktop)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let mut req = req.clone();
    if let Some(range) = req.headers.get("Range").and_then(limit_range) {
        req.headers.insert("Range".to_string(), range);
    }
    if track.path.is_none() && track.remote {
        return desktop.server.track_file(&req, track.id);
    }
    media::tracks_file(&req, &desktop.library)
}

/// The range with at most the size of a part, none when it already is small enough
fn limit_range(range: &str) -> Option<String> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    let start = start.parse::<u64>().ok()?;
    let limit = start.checked_add(MAX_RANGE - 1)?;
    let is_small = end.parse::<u64>().is_ok_and(|end| end <= limit);
    (!is_small).then(|| format!("bytes={start}-{limit}"))
}

fn covers_show(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let res = media::covers_show(req, &desktop.library)?;
    if res.status != Status::NotFound || !desktop.server.is_logged_in() {
        return Ok(res);
    }
    let id = req.params.get("cover_id").map_or("", String::as_str);
    match desktop.server.load_cover(id) {
        Ok(true) => media::covers_show(req, &desktop.library),
        Ok(false) => Ok(res),
        Err(error) => {
            log::info!("Can't load cover {id}: {error}");
            Ok(Response::with_status(Status::BadGateway))
        }
    }
}

fn desktop_track_url(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let Some(track) = find_track(req, desktop)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let url = if !PLAYS_URLS {
        format!("/api/tracks/{}/file", track.id)
    } else if let Some(path) = &track.path {
        let Some(path) = music_file_path(&desktop.library.music_path(), path) else {
            return Ok(Response::with_status(Status::NotFound));
        };
        file_url(&path.to_string_lossy())
    } else {
        match desktop.server.track_url(track.id) {
            Ok(url) => url,
            Err(error) => {
                log::info!("Can't stream track {}: {error}", track.id);
                return Ok(Response::with_status(Status::BadGateway));
            }
        }
    };
    Ok(Response::with_json(api::DesktopTrackUrlResponse { url }))
}

fn file_url(path: &str) -> String {
    format!("file://{}", utf8_percent_encode(path, FILE_URL))
}

fn find_track(req: &Request, desktop: &Desktop) -> Result<Option<Track>> {
    let id = req.params.get("track_id").and_then(|id| id.parse().ok());
    id.map_or(Ok(None), |id| find(&desktop.library.database, id))
}

// MARK: Handlers
fn desktop_show(_: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    Ok(Response::with_json(desktop.state()?))
}

fn desktop_folder(_: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    desktop.pick_folder();
    Ok(Response::with_status(Status::Accepted))
}

fn desktop_login(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let body = match req.parse_body::<api::DesktopServerBody>() {
        Ok(body) => body,
        Err(status) => return Ok(Response::with_status(status)),
    };
    let Some(url) = parse_url(&body.url) else {
        return Ok(field_error("url", "url_invalid"));
    };
    match login(url, body.email.trim().to_string(), body.password) {
        LoginResult::Success(account) => {
            desktop.oidc.cancel();
            desktop.log_in(account)?;
        }
        LoginResult::Invalid(report) => {
            return Ok(Response::with_status(Status::BadRequest).json(report));
        }
        LoginResult::Refused(status) => return Ok(Response::with_status(status)),
        LoginResult::Unreachable => return Ok(Response::with_status(Status::BadGateway)),
    }
    desktop_show(req, desktop)
}

fn desktop_server_config(req: &Request, _: &Arc<Desktop>) -> Result<Response> {
    #[derive(serde::Deserialize)]
    struct Query {
        url: String,
    }
    let query = req.url.query().unwrap_or_default();
    let address = serde_urlencoded::from_str::<Query>(query).ok();
    let Some(url) = address.and_then(|query| parse_url(&query.url)) else {
        return Ok(field_error("url", "url_invalid"));
    };
    match server_config(url) {
        Ok(config) => Ok(Response::with_json(config)),
        Err(ServerError::Status(status)) => Ok(Response::with_status(status)),
        Err(_) => Ok(Response::with_status(Status::BadGateway)),
    }
}

fn desktop_oidc_login(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let body = match req.parse_body::<api::DesktopOidcBody>() {
        Ok(body) => body,
        Err(status) => return Ok(Response::with_status(status)),
    };
    let Some(url) = parse_url(&body.url) else {
        return Ok(field_error("url", "url_invalid"));
    };
    let authorize_url = desktop.start_oidc_login(url)?;
    Ok(Response::with_json(api::DesktopOidcResponse {
        authorize_url,
    }))
}

fn desktop_spotify_update(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let body = match req.parse_body::<api::DesktopSpotifyBody>() {
        Ok(body) => body,
        Err(status) => return Ok(Response::with_status(status)),
    };
    let (client_id, client_secret) = (body.client_id.trim(), body.client_secret.trim());
    for (field, value) in [("client_id", client_id), ("client_secret", client_secret)] {
        if value.is_empty() || value.len() > 128 {
            return Ok(field_error(field, "required"));
        }
    }
    desktop.set_spotify(Some(SpotifyCredentials {
        client_id: client_id.to_string(),
        client_secret: client_secret.to_string(),
    }))?;
    desktop_show(req, desktop)
}

fn desktop_spotify_delete(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    desktop.set_spotify(None)?;
    desktop_show(req, desktop)
}

fn desktop_logout(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    desktop.log_out()?;
    desktop_show(req, desktop)
}

fn desktop_sync(_: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    desktop.sync.request();
    Ok(Response::with_status(Status::Accepted))
}

fn desktop_pins(req: &Request, desktop: &Arc<Desktop>) -> Result<Response> {
    let body = match req.parse_body::<api::PinBody>() {
        Ok(body) => body,
        Err(status) => return Ok(Response::with_status(status)),
    };
    let id = match (ItemType::from(body.item_type), body.item_id) {
        (ItemType::Track, _) => return Ok(field_error("itemType", "invalid")),
        (ItemType::Library, _) => Uuid::nil(),
        (_, Some(id)) => id,
        (_, None) => return Ok(field_error("itemId", "required")),
    };
    if !desktop.set_pinned(body.item_type.into(), id, body.pinned)? {
        return Ok(Response::with_status(Status::NotFound));
    }
    desktop_show(req, desktop)
}

/// A validation report with one error
fn field_error(field: &str, code: &str) -> Response {
    let report = HashMap::from([(field.to_string(), vec![code.to_string()])]);
    Response::with_status(Status::BadRequest).json(api::Report(report))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_limit_range() {
        for (range, expected) in [
            ("bytes=0-", Some("bytes=0-1048575")),
            ("bytes=100-", Some("bytes=100-1048675")),
            ("bytes=0-9999999", Some("bytes=0-1048575")),
            ("bytes=0-1", None),
            ("bytes=-50", None),
            ("bytes=18446744073709551615-", None),
            ("wrong", None),
        ] {
            assert_eq!(limit_range(range).as_deref(), expected, "{range}");
        }
    }

    #[test]
    fn test_file_url() {
        assert_eq!(
            file_url("/music/Bj\u{f6}rk/50% #1?.mp3"),
            "file:///music/Bj%C3%B6rk/50%25%20%231%3F.mp3"
        );
    }
}

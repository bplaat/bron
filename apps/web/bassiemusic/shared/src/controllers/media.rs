/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The files of tracks and covers. The app checks the user of these requests, as the elements of a
//! page can not send the header of its session.

use std::fs::File;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::Result;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use small_http::{Request, Response, Status};
use uuid::Uuid;

use crate::context::Context;
use crate::controllers::require_path_id;
use crate::covers;
use crate::database::{find, first, id_literal};
use crate::models::{Album, Track};
use crate::text::{file_extension, track_file_name};

#[derive(Default, Deserialize)]
#[serde(default)]
struct MediaQuery {
    download: bool,
    size: Option<u32>,
}

/// Parse the query parameters of a media request
macro_rules! parse_media_query {
    ($req:expr) => {{
        let query = $req.url.query().unwrap_or_default();
        let Ok(query) = serde_urlencoded::from_str::<MediaQuery>(query) else {
            return Ok(Response::with_status(Status::BadRequest));
        };
        query
    }};
}

// MARK: Tracks
/// Answer with the file of a track in the music folder
pub fn tracks_file(req: &Request, ctx: &Context) -> Result<Response> {
    let query = parse_media_query!(req);
    let id = require_path_id!(req, "track_id");
    let Some(track) = find::<Track>(&ctx.database, id)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let Some(path) = track.path.as_ref().filter(|_| track.missing_at.is_none()) else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let Some(file_path) = music_file_path(&ctx.music_path(), path) else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let mut res = match File::open(file_path) {
        Ok(file) => Response::with_file(req, file, mime(path), None)?,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Response::with_status(Status::NotFound));
        }
        Err(error) => return Err(error.into()),
    };
    if query.download {
        res = res.header("Content-Disposition", content_disposition(ctx, &track)?);
    }
    Ok(res.header("Cache-Control", "private, no-cache"))
}

/// The MIME type of a music file. The codec is not enough, as Opus can be in Ogg and WebM.
fn mime(path: &str) -> &'static str {
    match file_extension(path).as_deref() {
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("webm") => "audio/webm",
        _ => "audio/ogg",
    }
}

/// The file of a track in the music folder, none when the path would leave that folder. Links in
/// the folder can go outside of it.
pub fn music_file_path(music_path: &Path, path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
        .then(|| music_path.join(path))
}

/// The header that saves a track with the last part of its file name
fn content_disposition(ctx: &Context, track: &Track) -> Result<String> {
    let album = find::<Album>(&ctx.database, track.album_id)?.unwrap_or_default();
    let path = track_file_name(track, &album, &album_artist(ctx, album.id)?);
    let name = path.rsplit('/').next().unwrap_or_default();
    // Old clients only know the ASCII name, which can't have quotes and control characters
    let ascii = name.replace(
        |c: char| !matches!(c, ' '..='~') || c == '"' || c == '\\',
        "_",
    );
    let encoded = utf8_percent_encode(name, NON_ALPHANUMERIC);
    Ok(format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"
    ))
}

fn album_artist(ctx: &Context, album_id: Uuid) -> Result<String> {
    Ok(first(
        &ctx.database,
        &format!(
            "SELECT ar.name FROM album_artists l JOIN artists ar ON ar.id = l.artist_id
                WHERE l.album_id = {} ORDER BY l.position LIMIT 1",
            id_literal(album_id)
        ),
        (),
    )?
    .unwrap_or_default())
}

// MARK: Covers
/// Answer with a cover in the data folder
pub fn covers_show(req: &Request, ctx: &Context) -> Result<Response> {
    let query = parse_media_query!(req);
    let id = req.params.get("cover_id").cloned().unwrap_or_default();
    if query
        .size
        .is_some_and(|size| !covers::THUMBNAIL_SIZES.contains(&size))
    {
        return Ok(Response::with_status(Status::BadRequest));
    }
    let Some((file, mime)) = ctx.covers.open(&id, query.size)? else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let res = Response::with_file(req, file, mime, None)?;
    if !matches!(
        res.status,
        Status::Ok | Status::PartialContent | Status::NotModified
    ) {
        return Ok(res);
    }
    Ok(res.header("Cache-Control", "private, max-age=31536000, immutable"))
}

// MARK: Tests
#[cfg(test)]
mod test {

    use super::*;
    use crate::samples::{cover, mp3};
    use crate::test_utils::{Client, TestClient, TestLibrary, body, json};

    #[test]
    fn test_file_ranges() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let file = std::fs::read(library.ctx.music_path().join("Alpha/1.mp3")).unwrap();
        let path = format!("/tracks/{}/file", library.id("tracks", "One"));
        let url = format!("http://localhost/api{path}");

        let mut res = client.get(&path);
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.headers.get("Content-Type"), Some("audio/mpeg"));
        assert_eq!(res.headers.get("Accept-Ranges"), Some("bytes"));
        assert_eq!(res.headers.get("Cache-Control"), Some("private, no-cache"));
        let etag = res.headers.get("ETag").unwrap().to_string();
        assert_eq!(body(&mut res), file);

        for (range, expected) in [
            ("bytes=0-99", &file[..100]),
            ("bytes=100-199", &file[100..200]),
            ("bytes=-50", &file[file.len() - 50..]),
        ] {
            let mut res = client.send(Request::get(&url).header("Range", range));
            assert_eq!(res.status, Status::PartialContent);
            assert!(res.headers.get("Content-Range").is_some());
            assert_eq!(body(&mut res), expected);
        }
        let res = client.send(Request::get(&url).header("Range", "bytes=99999999-"));
        assert_eq!(res.status, Status::RangeNotSatisfiable);
        let res = client.send(Request::get(&url).header("If-None-Match", etag));
        assert_eq!(res.status, Status::NotModified);
        let res = client.send(Request::head(&url));
        assert_eq!(res.status, Status::Ok);
    }

    #[test]
    fn test_mime() {
        for (path, expected) in [
            ("a/b.MP3", "audio/mpeg"),
            ("a.m4a", "audio/mp4"),
            ("a.ogg", "audio/ogg"),
            ("a.oga", "audio/ogg"),
            ("a.opus", "audio/ogg"),
            ("a.webm", "audio/webm"),
        ] {
            assert_eq!(mime(path), expected);
        }
    }

    #[test]
    fn test_webm_without_tags() {
        let library = TestLibrary::new();
        let webm = include_bytes!("../fixtures/tone.webm");
        for name in ["First song", "Second song"] {
            library.write(&format!("Downloads/{name}.webm"), webm);
        }
        library.scan();
        assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 1);
        library.id("albums", "Downloads");
        library.id("artists", "Unknown Artist");

        let client = Client::new(&library.ctx);
        let id = library.id("tracks", "First song");
        let res = client.get(&format!("/tracks/{id}/file"));
        assert_eq!(res.headers.get("Content-Type"), Some("audio/webm"));
    }

    #[test]
    fn test_only_known_files_in_the_music_folder() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let id = library.id("tracks", "One");
        let path = format!("/tracks/{id}/file");
        std::fs::write(library.folder.path().join("secret.mp3"), "secret").unwrap();
        for wrong in ["../secret.mp3", "/etc/passwd", "Alpha/../../secret.mp3"] {
            library
                .ctx
                .database
                .execute(
                    "UPDATE tracks SET path = ? WHERE id = ?",
                    (wrong.to_string(), id),
                )
                .unwrap();
            assert_eq!(client.get(&path).status, Status::NotFound, "{wrong}");
        }
        for wrong in ["..%2F..%2Fsecret.mp3", "Alpha%2F1.mp3"] {
            for path in [format!("/tracks/{wrong}/file"), format!("/covers/{wrong}")] {
                assert_eq!(client.get(&path).status, Status::NotFound, "{path}");
            }
        }

        // A file that is gone before the scan sees it, and after it
        let path = format!("/tracks/{}/file", library.id("tracks", "Two"));
        assert_eq!(client.get(&path).status, Status::Ok);
        library.remove("Alpha/2.mp3");
        assert_eq!(client.get(&path).status, Status::NotFound);
        library.scan();
        assert_eq!(client.get(&path).status, Status::NotFound);
    }

    #[test]
    fn test_download_name_is_escaped() {
        let library = TestLibrary::new();
        let tags = [
            ("TPE1", "Bj\u{f6}rk"),
            ("TALB", "A"),
            ("TRCK", "1"),
            ("TIT2", "\"x\"; filename=evil.exe\r\nSet-Cookie: a"),
        ];
        library.write("1.mp3", mp3(&tags, None));
        library.scan();
        let client = Client::new(&library.ctx);
        let id = library
            .ctx
            .database
            .query_some::<Uuid>("SELECT id FROM tracks", ())
            .unwrap();
        let res = client.get(&format!("/tracks/{id}/file?download=true"));
        let header = res.headers.get("Content-Disposition").unwrap();
        assert!(header.starts_with("attachment; filename=\"Bj_rk - A - 01 - _x_; filename=evil"));
        assert!(header.contains("; filename*=UTF-8''Bj%C3%B6rk"));
        assert_eq!(header.matches('"').count(), 2);
        assert!(!header.contains(['\r', '\n']));
        let res = client.get(&format!("/tracks/{id}/file"));
        assert_eq!(res.headers.get("Content-Disposition"), None);
    }

    #[test]
    fn test_covers() {
        let library = TestLibrary::with_music();
        library.write("Alpha/cover.jpg", cover([1, 2, 3]).unwrap());
        library.scan();
        let client = Client::new(&library.ctx);
        let album = json(&client.get(&format!("/albums/{}", library.id("albums", "First"))));
        let id = album["album"]["coverId"].as_str().unwrap();
        assert_eq!(album["tracks"][0]["coverId"], id);

        for size in [512, 128] {
            let mut res = client.get(&format!("/covers/{id}?size={size}"));
            assert_eq!(res.status, Status::Ok);
            assert_eq!(res.headers.get("Content-Type"), Some("image/jpeg"));
            assert_eq!(
                res.headers.get("Cache-Control"),
                Some("private, max-age=31536000, immutable")
            );
            let image = image::decode(&body(&mut res)).unwrap();
            assert_eq!(image.largest_frame().bitmap().width(), size);
        }
        assert_eq!(client.get(&format!("/covers/{id}")).status, Status::Ok);
        for query in ["size=100000", "size=-1"] {
            let res = client.get(&format!("/covers/{id}?{query}"));
            assert_eq!(res.status, Status::BadRequest);
        }
        let res = client.get(&format!("/covers/{}", "0".repeat(64)));
        assert_eq!(res.status, Status::NotFound);
    }
}

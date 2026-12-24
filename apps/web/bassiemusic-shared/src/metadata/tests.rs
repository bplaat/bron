/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::{Value, json};
use small_http::Response;

use super::*;
use crate::samples::cover;
use crate::test_utils::{Client, TestClient, TestLibrary, json};

/// Deezer and Spotify on one server, with tracks as long as the samples. Both know Alpha, Spotify thinks Beta is Beta Band, and the
/// requests are counted.
struct FakeCatalog {
    url: String,
    requests: Arc<AtomicUsize>,
    spotify_broken: Arc<AtomicBool>,
    deezer_knows_alpha: Arc<AtomicBool>,
}

fn deezer_track(id: i64, title: &str, position: i64) -> Value {
    deezer_track_of("Alpha", id, title, position)
}

fn deezer_track_of(artist: &str, id: i64, title: &str, position: i64) -> Value {
    json!({ "id": id, "title": title, "artist": { "name": artist }, "isrc": format!("ISRC{id}"),
        "duration": 30, "track_position": position, "disk_number": 1, "explicit_lyrics": false })
}

impl FakeCatalog {
    fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let spotify_broken = Arc::new(AtomicBool::new(false));
        let deezer_knows_alpha = Arc::new(AtomicBool::new(true));
        let (base, count, broken, knows_alpha) = (
            url.clone(),
            requests.clone(),
            spotify_broken.clone(),
            deezer_knows_alpha.clone(),
        );
        let photo = cover([200, 40, 40]).unwrap();
        thread::spawn(move || {
            small_http::serve(listener, move |req| {
                count.fetch_add(1, Ordering::Relaxed);
                let query = req.url.query().unwrap_or_default();
                let list = |data: Value| Response::with_json(json!({ "data": data, "next": null }));
                match req.url.path() {
                    // Spotify
                    "/api/token" if broken.load(Ordering::Relaxed) => {
                        Response::with_status(Status::BadRequest)
                    }
                    "/api/token" => {
                        Response::with_json(json!({ "access_token": "token", "expires_in": 3600 }))
                    }
                    "/v1/search" => {
                        let image =
                            |size| json!({ "url": format!("{base}/photo/{size}"), "width": size });
                        let (id, name) = if query.contains("q=Alpha") {
                            ("alpha", "Alpha")
                        } else {
                            ("beta", "Beta Band")
                        };
                        Response::with_json(json!({ "artists": { "items": [
                            { "id": id, "name": name, "images": [image(640), image(160)] }
                        ], "next": null } }))
                    }
                    "/v1/artists/alpha/albums" => {
                        Response::with_json(json!({ "items": [{ "id": "only" }], "next": null }))
                    }
                    "/v1/albums/only" => Response::with_json(json!({
                        "name": "Spotify Only", "album_type": "album", "artists": [{ "name": "Alpha" }],
                        "release_date": "2010", "images": [],
                        "tracks": { "items": [
                            { "id": "s1", "name": "Five", "artists": [{ "name": "Alpha" }, { "name": "Gamma" }],
                                "disc_number": 1, "track_number": 1, "duration_ms": 30000, "explicit": true }
                        ], "next": null }
                    })),
                    "/photo/640" | "/cover" => Response::with_body(photo.clone()),
                    // Deezer
                    "/search/artist"
                        if query.contains("q=Alpha") && knows_alpha.load(Ordering::Relaxed) =>
                    {
                        list(
                            json!([{ "id": 1, "name": "Alpha", "picture_xl": format!("{base}/photo/640") }]),
                        )
                    }
                    "/search/artist" if query.contains("q=Epsilon") => {
                        list(json!([{ "id": 3, "name": "Epsilon" }]))
                    }
                    "/search/artist" => list(json!([])),
                    // The music of the imports that is not in the library
                    "/search/track" if query.contains("Gamma") => {
                        let album = json!({ "id": 20, "title": "Gamma Album" });
                        list(json!([
                            { "id": 202, "title": "Song B", "artist": { "name": "Gamma" }, "album": album },
                            { "id": 201, "title": "Song A", "artist": { "name": "Gamma" }, "album": album },
                        ]))
                    }
                    "/search/track" => list(json!([])),
                    "/search/album" if query.contains("Delta") => list(
                        json!([{ "id": 30, "title": "Delta Album", "artist": { "name": "Delta" } }]),
                    ),
                    "/album/20" => Response::with_json(json!({
                        "title": "Gamma Album", "artist": { "name": "Gamma" }, "record_type": "album"
                    })),
                    "/album/20/tracks" => list(json!([
                        deezer_track_of("Gamma", 201, "Song A", 1),
                        deezer_track_of("Gamma", 202, "Song B", 2),
                    ])),
                    "/album/30" => Response::with_json(json!({
                        "title": "Delta Album", "artist": { "name": "Delta" }, "record_type": "album"
                    })),
                    "/album/30/tracks" => {
                        list(json!([deezer_track_of("Delta", 301, "Delta One", 1)]))
                    }
                    "/artist/3/albums" => list(json!([{ "id": 40, "record_type": "single" }])),
                    "/album/40" => Response::with_json(json!({
                        "title": "Rising", "artist": { "name": "Epsilon" }, "record_type": "single"
                    })),
                    "/album/40/tracks" => {
                        list(json!([deezer_track_of("Epsilon", 401, "Rising", 1)]))
                    }
                    "/artist/1/albums" => list(json!([
                        { "id": 10, "record_type": "album" },
                        { "id": 11, "record_type": "single" },
                        { "id": 12, "record_type": "compile" },
                        { "id": 13, "record_type": "album" },
                    ])),
                    "/album/10" => Response::with_json(json!({
                        "title": "First (Remastered)", "artist": { "name": "Alpha" }, "record_type": "album",
                        "release_date": "2001-02-03", "label": "Label", "genres": { "data": [{ "name": "Rock" }] },
                        "cover_xl": format!("{base}/cover")
                    })),
                    "/album/10/tracks" => list(json!([
                        deezer_track(101, "One", 1),
                        deezer_track(102, "Two (Remastered)", 2),
                        deezer_track(103, "Extra", 3),
                    ])),
                    "/album/11" => Response::with_json(json!({
                        "title": "Later", "artist": { "name": "Alpha" }, "record_type": "single",
                        "release_date": "2020-01-01"
                    })),
                    "/album/11/tracks" => list(json!([deezer_track(111, "Four", 1)])),
                    "/album/13" => Response::with_json(json!({
                        "title": "Theirs", "artist": { "name": "Other" }, "record_type": "album"
                    })),
                    _ => Response::with_json(json!({ "error": { "code": 800 } })),
                }
            });
        });
        Self {
            url,
            requests,
            spotify_broken,
            deezer_knows_alpha,
        }
    }

    fn library(&self, catalog: bool, spotify: bool) -> TestLibrary {
        let mut library = TestLibrary::new();
        let metadata = Metadata::with_urls(&self.url, &self.url, &self.url);
        metadata.set_catalog(catalog);
        if spotify {
            metadata.set_spotify_credentials(Some(SpotifyCredentials {
                client_id: "id".to_string(),
                client_secret: "secret".to_string(),
            }));
        }
        library.ctx.metadata = Arc::new(metadata);
        let library = library.add_music();
        library.ctx.sync_metadata().unwrap();
        library
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::Relaxed)
    }
}

fn cover_id(library: &TestLibrary, name: &str) -> Option<String> {
    library
        .ctx
        .database
        .query_some(
            "SELECT cover_id FROM artists WHERE name = ?",
            name.to_string(),
        )
        .unwrap()
}

fn catalog_titles(library: &TestLibrary) -> Vec<String> {
    all(
        &library.ctx.database,
        "SELECT title FROM tracks WHERE catalog = 1 ORDER BY title",
        (),
    )
    .unwrap()
}

// MARK: Photos
#[test]
fn test_artists_get_their_photo_once() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(false, true);
    let photo = cover_id(&library, "Alpha").unwrap();
    assert!(library.ctx.covers.open(&photo, None).unwrap().is_some());
    // Another artist with a name that looks like it is not used
    assert_eq!(cover_id(&library, "Beta"), None);
    assert_eq!(
        library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NOT NULL"),
        2
    );
    // Without the catalog nothing is added
    assert!(catalog_titles(&library).is_empty());

    // The next syncs don't look them up again and keep the photo
    let requests = catalog.requests();
    library.write_track("Alpha/3.mp3", "Alpha", "First", 3, "Four");
    library.scan();
    library.ctx.sync_metadata().unwrap();
    assert_eq!(catalog.requests(), requests);
    assert_eq!(cover_id(&library, "Alpha"), Some(photo));
}

#[test]
fn test_failed_lookups_are_tried_again() {
    let catalog = FakeCatalog::start();
    catalog.spotify_broken.store(true, Ordering::Relaxed);
    let library = catalog.library(false, true);
    assert_eq!(cover_id(&library, "Alpha"), None);
    assert_eq!(
        library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NULL"),
        2
    );
    catalog.spotify_broken.store(false, Ordering::Relaxed);
    library.ctx.sync_metadata().unwrap();
    assert!(cover_id(&library, "Alpha").is_some());
}

#[test]
fn test_nothing_is_looked_up_without_credentials_and_catalog() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(false, false);
    assert_eq!(catalog.requests(), 0);
    assert_eq!(
        library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NULL"),
        2
    );
}

// MARK: Catalog
#[test]
fn test_catalog_adds_the_missing_releases() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(true, false);
    // The remastered release is the album of the files, with only the track that it does not have
    assert_eq!(catalog_titles(&library), ["Extra", "Four"]);
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 3);
    // The photo comes from Deezer without Spotify
    assert!(cover_id(&library, "Alpha").is_some());
    assert_eq!(
        library.count("SELECT COUNT(*) FROM artists WHERE catalog_checked_at IS NOT NULL"),
        2
    );

    let user = Client::new(&library.ctx);
    let album = json(&user.get(&format!("/albums/{}", library.id("albums", "First"))));
    assert_eq!(album["album"]["catalogTrackCount"], 1);
    let extra = &album["tracks"][2];
    assert_eq!(extra["title"], "Extra");
    assert_eq!(extra["catalog"], true);
    assert_eq!(extra["available"], false);
    assert_eq!(album["tracks"][0]["catalog"], false);

    let single = json(&user.get(&format!("/albums/{}", library.id("albums", "Later"))));
    assert_eq!(single["album"]["kind"], "single");
    assert_eq!(single["album"]["date"], "2020-01-01");
    assert_eq!(single["album"]["catalogTrackCount"], 1);
    assert!(single["album"]["coverId"].is_null());
    assert_eq!(single["label"], Value::Null);
    let track = json(&user.get(&format!("/tracks/{}", library.id("tracks", "Extra"))));
    assert_eq!(
        track["metadata"]["extra"]["DEEZER_TRACK_ID"],
        json!(["103"])
    );
    assert_eq!(track["metadata"]["isrc"], "ISRC103");

    // Albums of only the catalog are not recently added, but are in the library
    let home = json(&user.get("/home"));
    let added = home["recentlyAddedAlbums"].as_array().unwrap();
    assert!(added.iter().all(|album| album["title"] != "Later"));
    let info = json(&user.get("/library"));
    assert_eq!(info["catalogCount"], 2);
    assert_eq!(info["syncingMetadata"], false);

    // The next sync does not look the artists up again
    let requests = catalog.requests();
    library.ctx.sync_metadata().unwrap();
    assert_eq!(catalog.requests(), requests);
}

#[test]
fn test_spotify_finds_the_releases_that_deezer_does_not_know() {
    let catalog = FakeCatalog::start();
    catalog.deezer_knows_alpha.store(false, Ordering::Relaxed);
    let library = catalog.library(true, true);
    assert_eq!(catalog_titles(&library), ["Five"]);
    let five = library.id("tracks", "Five");
    let user = Client::new(&library.ctx);
    let track = json(&user.get(&format!("/tracks/{five}")));
    assert_eq!(
        track["metadata"]["extra"]["SPOTIFY_TRACK_ID"],
        json!(["s1"])
    );
    assert_eq!(track["track"]["artist"], "Alpha, Gamma");
    assert_eq!(track["track"]["artists"][1]["name"], "Gamma");
    assert_eq!(track["track"]["explicit"], true);
}

#[test]
fn test_files_take_the_place_of_catalog_tracks() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(true, false);
    let user = Client::new(&library.ctx);
    let (extra, four) = (library.id("tracks", "Extra"), library.id("tracks", "Four"));
    for id in [extra, four] {
        let like = json!({ "itemType": "track", "itemId": id, "liked": true });
        let res = user.put(&format!("/users/{}/likes", user.user.id), &like);
        assert_eq!(res.status, Status::NoContent);
    }
    let playlist = json!({ "name": "Mix", "public": false, "trackIds": [four] });
    let playlist = json(&user.post("/playlists", &playlist));

    // A file with the same tags gets the id of the catalog track
    library.write_track("Alpha/3.mp3", "Alpha", "First", 3, "Extra");
    library.scan();
    assert_eq!(library.id("tracks", "Extra"), extra);
    assert_eq!(catalog_titles(&library), ["Four"]);

    // Another version of it replaces the catalog track with its likes and places in playlists
    library.write_track("Alpha/4.mp3", "Alpha", "Later", 1, "Four (Live)");
    library.scan();
    library.ctx.sync_metadata().unwrap();
    assert!(catalog_titles(&library).is_empty());
    let live = library.id("tracks", "Four (Live)");
    let playlist = json(&user.get(&format!("/playlists/{}", playlist["id"].as_str().unwrap())));
    assert_eq!(playlist["tracks"][0]["id"], live.to_string());
    let liked = json(&user.get("/tracks?liked=true"));
    let liked = liked["data"].as_array().unwrap();
    assert_eq!(liked.len(), 2);
    assert!(liked.iter().all(|track| track["catalog"] == false));
}

#[test]
fn test_forget_catalog() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(true, false);
    let admin = Client::admin(&library.ctx);
    assert_eq!(
        Client::new(&library.ctx).delete("/library/catalog").status,
        Status::Forbidden
    );
    assert_eq!(admin.delete("/library/catalog").status, Status::NoContent);
    assert!(catalog_titles(&library).is_empty());
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 2);
    assert_eq!(
        library.count("SELECT COUNT(*) FROM artists WHERE catalog_checked_at IS NOT NULL"),
        0
    );
    // The next sync finds them again
    library.ctx.sync_metadata().unwrap();
    assert_eq!(catalog_titles(&library), ["Extra", "Four"]);
}

// MARK: Imports
#[test]
fn test_imported_music_that_is_not_in_the_library_is_added() {
    let catalog = FakeCatalog::start();
    let library = catalog.library(true, false);
    let client = Client::new(&library.ctx);
    let user = client.user;
    let import = |file: Value| {
        let file = serde_json::from_value(file).unwrap();
        crate::spotify_import::import(&library.ctx.database, user.id, file).unwrap()
    };
    let queued = || crate::spotify_import::queued_count(&library.ctx.database, user.id).unwrap();
    let likes = import(json!({
        "tracks": [
            { "artist": "Gamma", "album": "Gamma Album", "track": "Song A" },
            { "artist": "Nobody", "album": "Nothing", "track": "Missing" },
        ],
        "albums": [{ "artist": "Delta", "album": "Delta Album" }],
        "artists": [{ "name": "Epsilon" }],
    }));
    assert_eq!((likes.likes, likes.queued), (0, 4));
    let track = |title: &str, artist: &str| {
        json!({ "track": {
        "trackName": title, "artistName": artist, "albumName": "x" } })
    };
    let playlist = import(json!({ "playlists": [{ "name": "Mix", "items": [
        track("One", "Alpha"), track("Song B", "Gamma"), track("Two", "Alpha"),
    ] }] }));
    assert_eq!((playlist.playlists, playlist.queued), (1, 1));
    // Again in another order, the missing track is queued again at its new position but added once
    let playlist = import(json!({ "playlists": [{ "name": "Mix", "items": [
        track("Two", "Alpha"), track("One", "Alpha"), track("Song B", "Gamma"),
    ] }] }));
    assert_eq!((playlist.playlists, playlist.queued), (0, 1));
    let plays = import(json!([{ "ts": "2025-03-01T10:00:00Z", "ms_played": 20_000,
        "master_metadata_track_name": "Song A", "master_metadata_album_artist_name": "Gamma",
        "master_metadata_album_album_name": "Gamma Album" }]));
    assert_eq!((plays.plays, plays.queued), (0, 1));
    assert_eq!(queued(), 7);

    library.ctx.sync_metadata().unwrap();
    // Only what the catalog does not know waits, the found items of the playlists stay for the order
    assert_eq!(queued(), 1);
    assert_eq!(library.count("SELECT COUNT(*) FROM import_queue"), 7);
    assert_eq!(
        catalog_titles(&library),
        ["Delta One", "Extra", "Four", "Rising", "Song A", "Song B"]
    );
    let liked = |list: &str| {
        let res = json(&client.get(&format!("/{list}?liked=true")));
        let data = res["data"].as_array().unwrap().clone();
        data.into_iter()
            .map(|item| {
                item["title"]
                    .as_str()
                    .or(item["name"].as_str())
                    .unwrap()
                    .to_string()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(liked("tracks"), ["Song A"]);
    assert_eq!(liked("albums"), ["Delta Album"]);
    assert_eq!(liked("artists"), ["Epsilon"]);
    let playlists = json(&client.get("/playlists"));
    let id = playlists["data"][0]["id"].as_str().unwrap();
    let playlist = json(&client.get(&format!("/playlists/{id}")));
    let titles = playlist["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| track["title"].clone());
    assert_eq!(titles.collect::<Vec<_>>(), ["One", "Two", "Song B"]);
    // A stream of more than half of the track is a play
    let plays = json(&client.get(&format!("/users/{}/plays", user.id)));
    assert_eq!(plays["data"][0]["track"]["title"], "Song A");

    // What the catalog does not know is not looked up again soon
    let requests = catalog.requests();
    library.ctx.sync_metadata().unwrap();
    assert_eq!(catalog.requests(), requests);
}

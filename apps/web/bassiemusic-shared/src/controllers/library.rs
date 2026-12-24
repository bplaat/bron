/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;

use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::api;
use crate::context::Context;
use crate::database::{all, find, id_literal};
use crate::models::{Album, IndexQuery, ItemType, Sort, Track};
use crate::queries::{self, ListQuery, escape_like, tracks_of_artist};
use crate::text::search_text;

const HOME_LIMIT: i64 = 20;
const SEARCH_LIMIT: i64 = 20;
const TOP_TRACKS_LIMIT: i64 = 10;

// MARK: Lists
/// Find one page of a list and answer with it
macro_rules! list_response {
    ($ctx:expr, $query:expr, $list:expr, $response:ident, $load:expr) => {{
        let ids = $list.page(&$ctx.database, $query.page, $query.limit)?;
        Ok(Response::with_json(api::$response {
            pagination: api::Pagination {
                page: $query.page,
                limit: $query.limit,
                total: $list.total(&$ctx.database)?,
            },
            data: $load(&ids)?,
        }))
    }};
}
pub(crate) use list_response;

/// The order of a list, none when it does not have the sort
fn order(
    query: &IndexQuery,
    default: Sort,
    order: fn(Sort) -> Option<&'static str>,
) -> Option<String> {
    match query.sort {
        Sort::Default if query.liked => Some("l.updated_at DESC, l.rowid DESC"),
        Sort::Default => order(default),
        sort => order(sort),
    }
    .map(ToString::to_string)
}

fn artist_list(album_artists: bool) -> ListQuery {
    let mut list = ListQuery::new("artists ar", "ar.id");
    list.conditions.push(if album_artists {
        queries::VISIBLE_ALBUM_ARTIST.to_string()
    } else {
        format!(
            "({} OR {})",
            queries::VISIBLE_ALBUM_ARTIST,
            queries::VISIBLE_TRACK_ARTIST
        )
    });
    list
}

fn album_list() -> ListQuery {
    let mut list = ListQuery::new("albums a", "a.id");
    list.conditions.push(queries::VISIBLE_ALBUM.to_string());
    list
}

fn track_list() -> ListQuery {
    let mut list = ListQuery::new("tracks t", "t.id");
    list.conditions.push("t.missing_at IS NULL".to_string());
    list
}

fn genre_list(query: &str) -> ListQuery {
    let mut list = ListQuery::new("genres g", "g.id");
    list.conditions.push(queries::VISIBLE_GENRE.to_string());
    for word in query.split_whitespace() {
        list.conditions
            .push("g.name LIKE ? ESCAPE '\\'".to_string());
        list.params.push(format!("%{}%", escape_like(word)).into());
    }
    list.order = "g.name COLLATE NOCASE, g.id".to_string();
    list
}

// MARK: Home
pub(crate) fn library_home(_: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let user_id = id_literal(user.id);
    let db = &ctx.database;

    // Without the albums that are only in the catalog, which come in all at once
    let mut added = album_list();
    added.conditions.push(
        "EXISTS (SELECT 1 FROM tracks v WHERE v.album_id = a.id AND v.missing_at IS NULL AND v.catalog = 0)"
            .to_string(),
    );
    added.order = "a.created_at DESC, a.rowid DESC".to_string();
    // The last plays are enough, so a long history stays fast
    let played = all::<Uuid>(
        db,
        format!(
            "SELECT t.album_id FROM (SELECT track_id, played_at FROM plays WHERE user_id = {user_id}
                    ORDER BY played_at DESC LIMIT 1000) p
                JOIN tracks t ON t.id = p.track_id AND t.missing_at IS NULL
                GROUP BY t.album_id ORDER BY MAX(p.played_at) DESC LIMIT {HOME_LIMIT}"
        ),
        (),
    )?;
    let play_counts = format!(
        "(SELECT track_id, COUNT(*) AS count FROM plays WHERE user_id = {user_id} GROUP BY track_id) p"
    );
    let artists = all::<Uuid>(
        db,
        format!(
            "SELECT l.artist_id FROM {play_counts} JOIN tracks t ON t.id = p.track_id AND t.missing_at IS NULL
                JOIN track_artists l ON l.track_id = p.track_id
                GROUP BY l.artist_id ORDER BY SUM(p.count) DESC, l.artist_id LIMIT {HOME_LIMIT}"
        ),
        (),
    )?;
    let tracks = all::<Uuid>(
        db,
        format!(
            "SELECT p.track_id FROM {play_counts} JOIN tracks t ON t.id = p.track_id AND t.missing_at IS NULL
                ORDER BY p.count DESC, p.track_id LIMIT {HOME_LIMIT}"
        ),
        (),
    )?;
    Ok(Response::with_json(api::HomeResponse {
        recently_added_albums: queries::albums(ctx, user.id, &added.first(db, HOME_LIMIT)?)?,
        recently_played_albums: queries::albums(ctx, user.id, &played)?,
        most_played_artists: queries::artists(ctx, user.id, &artists)?,
        most_played_tracks: queries::tracks(ctx, user.id, &tracks)?,
    }))
}

// MARK: Search
pub(crate) fn search(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let query = req.validated_query::<IndexQuery>()?;
    if query.q.trim().is_empty() {
        return Ok(Response::with_json(api::SearchResponse {
            artists: Vec::new(),
            albums: Vec::new(),
            tracks: Vec::new(),
            playlists: Vec::new(),
            genres: Vec::new(),
        }));
    }

    // Names that start with the query are the best matches
    let start = format!("{}%", escape_like(&search_text(&query.q)));
    let find = |mut list: ListQuery, search: &str, name: &str| {
        list.search(search, &query.q);
        list.order = format!("{name} NOT LIKE ? ESCAPE '\\', {name}, {}", list.id);
        list.params.push(start.clone().into());
        list.first(&ctx.database, SEARCH_LIMIT)
    };
    let artists = find(artist_list(false), "ar.search", "ar.sort_name")?;
    let albums = find(album_list(), "a.search", "a.sort_title")?;
    let tracks = find(track_list(), "t.search", "t.sort_title")?;
    let playlists =
        super::playlists::playlist_list(user.id, &query.q).first(&ctx.database, SEARCH_LIMIT)?;
    let genres = genre_list(&query.q).first(&ctx.database, SEARCH_LIMIT)?;
    Ok(Response::with_json(api::SearchResponse {
        artists: queries::artists(ctx, user.id, &artists)?,
        albums: queries::albums(ctx, user.id, &albums)?,
        tracks: queries::tracks(ctx, user.id, &tracks)?,
        playlists: queries::playlists(ctx, user.id, &playlists)?,
        genres: queries::genres(ctx, &genres)?,
    }))
}

// MARK: Artists
pub(crate) fn artists_index(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let query = req.validated_query::<IndexQuery>()?;
    let Some(order) = order(&query, Sort::Name, |sort| match sort {
        Sort::Name => Some("ar.sort_name, ar.rowid"),
        Sort::NameDesc => Some("ar.sort_name DESC, ar.rowid DESC"),
        Sort::CreatedAt => Some("ar.created_at, ar.rowid"),
        Sort::CreatedAtDesc => Some("ar.created_at DESC, ar.rowid DESC"),
        _ => None,
    }) else {
        return Ok(Response::with_status(Status::BadRequest));
    };
    let mut list = artist_list(query.album_artists);
    list.order = order;
    list.search("ar.search", &query.q);
    if query.liked {
        list.liked(ItemType::Artist, user.id);
    }
    list_response!(ctx, query, list, ArtistIndexResponse, |ids: &[Uuid]| {
        queries::artists(ctx, user.id, ids)
    })
}

pub(crate) fn artists_show(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let id = req.param::<Uuid>("artist_id")?;
    let mut artists = queries::artists(ctx, user.id, &[id])?;
    let artist = artists.pop().ok_or(HttpError::new(Status::NotFound))?;
    let id = id_literal(id);
    let made = format!("a.id IN (SELECT album_id FROM album_artists WHERE artist_id = {id})");
    let appears = format!(
        "a.id IN (SELECT t.album_id FROM track_artists l JOIN tracks t ON t.id = l.track_id
            WHERE l.artist_id = {id} AND t.missing_at IS NULL) AND NOT {made}"
    );
    let albums = |condition: String| {
        let mut list = album_list();
        list.conditions.push(condition);
        list.order = "a.date DESC, a.sort_title, a.id".to_string();
        // SQLite sees a negative limit as none
        queries::albums(ctx, user.id, &list.first(&ctx.database, -1)?)
    };
    let mut tracks = track_list();
    tracks.conditions.push(tracks_of_artist(&id));
    tracks.order = format!(
        "(SELECT COUNT(*) FROM plays WHERE track_id = t.id AND user_id = {}) DESC, t.rowid",
        id_literal(user.id)
    );
    Ok(Response::with_json(api::ArtistResponse {
        artist,
        albums: albums(made)?,
        appears_on: albums(appears)?,
        top_tracks: queries::tracks(
            ctx,
            user.id,
            &tracks.first(&ctx.database, TOP_TRACKS_LIMIT)?,
        )?,
    }))
}

// MARK: Albums
pub(crate) fn albums_index(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let query = req.validated_query::<IndexQuery>()?;
    let Some(order) = order(&query, Sort::Title, |sort| match sort {
        Sort::Title => Some("a.sort_title, a.rowid"),
        Sort::TitleDesc => Some("a.sort_title DESC, a.rowid DESC"),
        Sort::Artist => Some("a.sort_artist, a.id"),
        Sort::ArtistDesc => Some("a.sort_artist DESC, a.id DESC"),
        Sort::Date => Some("a.date, a.sort_title, a.id"),
        Sort::DateDesc => Some("a.date DESC, a.sort_title, a.id"),
        Sort::CreatedAt => Some("a.created_at, a.rowid"),
        Sort::CreatedAtDesc => Some("a.created_at DESC, a.rowid DESC"),
        _ => None,
    }) else {
        return Ok(Response::with_status(Status::BadRequest));
    };
    let mut list = album_list();
    list.order = order;
    list.search("a.search", &query.q);
    if query.liked {
        list.liked(ItemType::Album, user.id);
    }
    if let Some(artist_id) = query.artist_id {
        list.conditions.push(format!(
            "a.id IN (SELECT album_id FROM album_artists WHERE artist_id = {})",
            id_literal(artist_id)
        ));
    }
    if let Some(genre_id) = query.genre_id {
        list.conditions.push(format!(
            "a.id IN (SELECT t.album_id FROM track_genres l JOIN tracks t ON t.id = l.track_id
                WHERE l.genre_id = {} AND t.missing_at IS NULL)",
            id_literal(genre_id)
        ));
    }
    list_response!(ctx, query, list, AlbumIndexResponse, |ids: &[Uuid]| {
        queries::albums(ctx, user.id, ids)
    })
}

pub(crate) fn albums_show(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let id = req.param::<Uuid>("album_id")?;
    let row = find::<Album>(&ctx.database, id)?.ok_or(HttpError::new(Status::NotFound))?;
    let mut albums = queries::albums(ctx, user.id, &[id])?;
    let album = albums.pop().ok_or(HttpError::new(Status::NotFound))?;
    let id = id_literal(id);
    let mut tracks = track_list();
    tracks.conditions.push(format!("t.album_id = {id}"));
    tracks.order = "t.disc, t.track, t.sort_title, t.id".to_string();
    let genres = all::<Uuid>(
        &ctx.database,
        format!(
            "SELECT l.genre_id FROM track_genres l JOIN tracks t ON t.id = l.track_id AND t.missing_at IS NULL
                WHERE t.album_id = {id} GROUP BY l.genre_id ORDER BY COUNT(*) DESC, MIN(l.position), l.genre_id"
        ),
        (),
    )?;
    Ok(Response::with_json(api::AlbumResponse {
        album,
        genres: queries::genres(ctx, &genres)?,
        label: row.label,
        copyright: row.copyright,
        tracks: queries::tracks(ctx, user.id, &tracks.first(&ctx.database, -1)?)?,
    }))
}

// MARK: Tracks
pub(crate) fn tracks_index(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let query = req.validated_query::<IndexQuery>()?;
    let Some(order) = order(&query, Sort::Artist, |sort| match sort {
        Sort::Artist => Some("a.sort_artist, a.id, t.disc, t.track, t.rowid"),
        Sort::ArtistDesc => Some("a.sort_artist DESC, a.id DESC, t.disc, t.track, t.rowid"),
        Sort::Title => Some("t.sort_title, t.rowid"),
        Sort::TitleDesc => Some("t.sort_title DESC, t.rowid DESC"),
        Sort::Plays => Some("COALESCE(p.count, 0), t.rowid"),
        Sort::PlaysDesc => Some("COALESCE(p.count, 0) DESC, t.rowid"),
        Sort::CreatedAt => Some("t.created_at, t.rowid"),
        Sort::CreatedAtDesc => Some("t.created_at DESC, t.rowid DESC"),
        _ => None,
    }) else {
        return Ok(Response::with_status(Status::BadRequest));
    };
    let mut list = track_list();
    list.order = order;
    list.search("t.search", &query.q);
    if query.liked {
        list.liked(ItemType::Track, user.id);
    }
    if let Some(artist_id) = query.artist_id {
        list.conditions
            .push(tracks_of_artist(&id_literal(artist_id)));
    }
    if let Some(genre_id) = query.genre_id {
        list.conditions.push(format!(
            "t.id IN (SELECT track_id FROM track_genres WHERE genre_id = {})",
            id_literal(genre_id)
        ));
    }
    let total = list.total(&ctx.database)?;
    // Only the page needs the tables to sort on
    if list.order.starts_with("a.") {
        list.from += " JOIN albums a ON a.id = t.album_id";
    } else if list.order.contains("p.count") {
        list.from += &format!(
            " LEFT JOIN (SELECT track_id, COUNT(*) AS count FROM plays WHERE user_id = {} GROUP BY track_id) p
                ON p.track_id = t.id",
            id_literal(user.id)
        );
    }
    let ids = list.page(&ctx.database, query.page, query.limit)?;
    Ok(Response::with_json(api::TrackIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: queries::tracks(ctx, user.id, &ids)?,
    }))
}

pub(crate) fn tracks_show(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let id = req.param::<Uuid>("track_id")?;
    let (Some(row), Some(track)) = (
        find::<Track>(&ctx.database, id)?,
        queries::tracks(ctx, user.id, &[id])?.pop(),
    ) else {
        return Ok(Response::with_status(Status::NotFound));
    };
    Ok(Response::with_json(api::TrackResponse {
        track,
        path: row.path.filter(|_| user.is_admin),
        bitrate: row.bitrate,
        sample_rate: row.sample_rate,
        channels: row.channels,
        metadata: serde_json::from_str(&row.metadata)?,
    }))
}

// MARK: Genres
pub(crate) fn genres_index(req: &Request, ctx: &Context) -> Result<Response> {
    let query = req.validated_query::<IndexQuery>()?;
    let list = genre_list(&query.q);
    list_response!(ctx, query, list, GenreIndexResponse, |ids: &[Uuid]| {
        queries::genres(ctx, ids)
    })
}

pub(crate) fn genres_show(req: &Request, ctx: &Context) -> Result<Response> {
    let id = req.param::<Uuid>("genre_id")?;
    let genre = queries::genres(ctx, &[id])?
        .pop()
        .ok_or(HttpError::new(Status::NotFound))?;
    Ok(Response::with_json(genre))
}

// MARK: Library
pub(crate) fn library_show(_: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let db = &ctx.database;
    let (track_count, size, duration_ms) = db.query_some::<(i64, i64, i64)>(
        "SELECT COUNT(*), COALESCE(SUM(size), 0), COALESCE(SUM(duration_ms), 0) FROM tracks WHERE missing_at IS NULL",
        (),
    )?;
    let (missing_count, catalog_count) = db.query_some::<(i64, i64)>(
        "SELECT COUNT(*) FILTER (WHERE missing_at IS NOT NULL),
            COUNT(*) FILTER (WHERE missing_at IS NULL AND catalog = 1) FROM tracks",
        (),
    )?;
    let status = ctx.scanner.status();
    // Paths are only for admins
    let errors = if user.is_admin {
        status.errors
    } else {
        Vec::new()
    };
    Ok(Response::with_json(api::LibraryResponse {
        artist_count: artist_list(true).total(db)?,
        album_count: album_list().total(db)?,
        track_count,
        missing_count,
        catalog_count,
        size,
        duration_ms,
        scanning: status.scanning,
        scanned_files: status.scanned_files as i64,
        total_files: status.total_files as i64,
        last_scan_at: status.last_scan_at,
        syncing_metadata: ctx.metadata.is_syncing(),
        errors: errors
            .into_iter()
            .map(|error| api::ScanError {
                path: error.path,
                message: error.message,
            })
            .collect(),
    }))
}

pub(crate) fn library_scan(req: &Request, ctx: &Context) -> Result<Response> {
    authorize(ctx.user.is_admin)?;
    let body = req.parse_body::<api::ScanBody>()?;
    let ctx = ctx.clone();
    thread::Builder::new()
        .name("scan".to_string())
        .spawn(move || {
            if let Err(error) = ctx.scan(body.full).and_then(|()| ctx.sync_metadata()) {
                log::error!("Scan failed: {error:#}");
            }
        })?;
    Ok(Response::with_status(Status::Accepted))
}

pub(crate) fn library_missing_delete(_: &Request, ctx: &Context) -> Result<Response> {
    authorize(ctx.user.is_admin)?;
    ctx.forget_missing()?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn library_catalog_delete(_: &Request, ctx: &Context) -> Result<Response> {
    authorize(ctx.user.is_admin)?;
    ctx.forget_catalog()?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::samples::mp3;
    use crate::test_utils::{Client, TestClient, TestLibrary, json};

    fn titles(res: &Response, name: &str) -> Vec<String> {
        assert_eq!(res.status, Status::Ok);
        json(res)["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item[name].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn test_admin_routes() {
        let library = TestLibrary::with_music();
        let user = Client::new(&library.ctx);
        let admin = Client::admin(&library.ctx);
        library.write("broken.mp3", b"");
        library.remove("Beta/1.mp3");
        library.scan();

        let scan = json!({ "full": false });
        assert_eq!(user.post("/library/scan", &scan).status, Status::Forbidden);
        assert_eq!(user.delete("/library/missing").status, Status::Forbidden);
        let info = json(&user.get("/library"));
        assert_eq!(info["errors"], json!([]));
        assert_eq!(info["trackCount"], 2);
        assert_eq!(info["missingCount"], 1);
        assert_eq!(info["albumCount"], 1);
        assert_eq!(info["artistCount"], 1);
        let track = format!("/tracks/{}", library.id("tracks", "One"));
        assert_eq!(json(&user.get(&track))["path"], Value::Null);

        let info = json(&admin.get("/library"));
        assert_eq!(info["errors"][0]["path"], "broken.mp3");
        assert_eq!(json(&admin.get(&track))["path"], "Alpha/1.mp3");
        assert_eq!(admin.delete("/library/missing").status, Status::NoContent);
        assert_eq!(json(&admin.get("/library"))["missingCount"], 0);
        assert_eq!(admin.post("/library/scan", &scan).status, Status::Accepted);
    }

    #[test]
    fn test_lists() {
        let library = TestLibrary::with_music();
        library.write_track("Zed/1.mp3", "The Aardvarks", "100% _Best_", 1, "Alpha Song");
        library.scan();
        let client = Client::new(&library.ctx);
        let tracks = |query: &str| titles(&client.get(&format!("/tracks?{query}")), "title");
        let artists = |query: &str| titles(&client.get(&format!("/artists?{query}")), "name");
        let albums = |query: &str| titles(&client.get(&format!("/albums?{query}")), "title");

        // Sorting ignores the article
        assert_eq!(tracks(""), ["Alpha Song", "One", "Two", "Three"]);
        assert_eq!(
            tracks("sort=artist_desc"),
            ["Three", "One", "Two", "Alpha Song"]
        );
        assert_eq!(
            tracks("sort=title_desc"),
            ["Two", "Three", "One", "Alpha Song"]
        );
        assert_eq!(artists(""), ["The Aardvarks", "Alpha", "Beta"]);
        assert_eq!(
            artists("sort=name_desc"),
            ["Beta", "Alpha", "The Aardvarks"]
        );
        assert_eq!(albums("sort=artist"), ["100% _Best_", "First", "Second"]);
        for sort in ["plays", "plays_desc", "created_at", "created_at_desc"] {
            assert_eq!(tracks(&format!("sort={sort}")).len(), 4);
        }
        for sort in [
            "title",
            "title_desc",
            "artist_desc",
            "date",
            "date_desc",
            "created_at",
            "created_at_desc",
        ] {
            assert_eq!(albums(&format!("sort={sort}")).len(), 3);
        }

        // Paging
        let page = json(&client.get("/tracks?page=2&limit=3"));
        assert_eq!(
            page["pagination"],
            json!({ "page": 2, "limit": 3, "total": 4 })
        );
        assert_eq!(page["data"][0]["title"], "Three");

        // Every word has to be there, and wildcards are only text
        assert_eq!(tracks("q=alpha"), ["Alpha Song", "One", "Two"]);
        assert_eq!(tracks("q=ALPHA+two"), ["Two"]);
        for query in ["%25", "_", "%27%20OR%201", "%5C"] {
            assert_eq!(tracks(&format!("q={query}")).len(), 0, "{query}");
        }
        assert_eq!(albums("q=100%25"), ["100% _Best_"]);

        // Filters
        let artist_id = library.id("artists", "Alpha");
        assert_eq!(tracks(&format!("artist_id={artist_id}")), ["One", "Two"]);
        assert_eq!(albums(&format!("artist_id={artist_id}")), ["First"]);

        // Wrong parameters
        for path in [
            "/tracks?page=0",
            "/tracks?limit=501",
            "/tracks?sort=name",
            "/tracks?sort=wrong",
            "/tracks?artist_id=1",
            "/artists?sort=plays",
            "/albums?sort=name",
        ] {
            assert_eq!(client.get(path).status, Status::BadRequest, "{path}");
        }
    }

    #[test]
    fn test_details() {
        let library = TestLibrary::with_music();
        let tags = [
            ("TPE1", "Alpha\0Guest"),
            ("TPE2", "Beta"),
            ("TALB", "Mix"),
            ("TIT2", "Together"),
            ("TCON", "Pop\0Rock"),
            ("TPUB", "Label"),
            ("TXXX", "REPLAYGAIN_TRACK_GAIN\0-6.50 dB"),
        ];
        library.write("Mix/1.mp3", mp3(&tags, None));
        library.scan();
        let client = Client::new(&library.ctx);
        let artist = format!("/artists/{}", library.id("artists", "Alpha"));
        let artist = json(&client.get(&artist));
        assert_eq!(artist["artist"]["albumCount"], 1);
        assert_eq!(artist["artist"]["trackCount"], 3);
        assert_eq!(artist["artist"]["pinned"], false);
        assert_eq!(artist["albums"][0]["title"], "First");
        assert_eq!(artist["appearsOn"][0]["title"], "Mix");
        assert_eq!(artist["topTracks"].as_array().unwrap().len(), 3);

        // Guests are not album artists
        let count = |path: &str| json(&client.get(path))["pagination"]["total"].clone();
        assert_eq!(count("/artists"), 2);
        assert_eq!(count("/artists?album_artists=false"), 3);

        let album = json(&client.get(&format!("/albums/{}", library.id("albums", "Mix"))));
        assert_eq!(album["label"], "Label");
        assert_eq!(album["album"]["artists"][0]["name"], "Beta");
        assert_eq!(album["tracks"][0]["artists"][1]["name"], "Guest");
        assert_eq!(album["tracks"][0]["replayGainDb"], -6.5);
        assert_eq!(album["tracks"][0]["available"], true);
        let genre = &album["genres"][0];
        assert_eq!(genre["name"], "Pop");
        let genre_id = genre["id"].as_str().unwrap();
        let res = client.get(&format!("/genres/{genre_id}"));
        assert_eq!(res.status, Status::Ok);
        assert_eq!(count(&format!("/tracks?genre_id={genre_id}")), 1);
        assert_eq!(count(&format!("/albums?genre_id={genre_id}")), 1);
        assert_eq!(count("/genres"), 2);
        assert_eq!(count("/genres?q=ro"), 1);

        let search = json(&client.get("/search?q=to"));
        assert_eq!(search["tracks"][0]["title"], "Together");
        let search = json(&client.get("/search?q=a"));
        assert_eq!(search["artists"][0]["name"], "Alpha");
        assert_eq!(json(&client.get("/search?q="))["tracks"], json!([]));

        for name in ["artists", "albums", "tracks", "genres", "playlists"] {
            let res = client.get(&format!("/{name}/{}", Uuid::now_v7()));
            assert_eq!(res.status, Status::NotFound);
            let res = client.get(&format!("/{name}/wrong"));
            assert_eq!(res.status, Status::BadRequest);
        }
    }

    #[test]
    fn test_home() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let play = |title: &str| {
            json!({
                "id": Uuid::now_v7(), "trackId": library.id("tracks", title),
                "playedAt": jiff::Timestamp::now(),
            })
        };
        let body = json!({ "plays": [play("Three"), play("Three"), play("One")] });
        client.post(&format!("/users/{}/plays", client.user.id), &body);
        let home = json(&client.get("/home"));
        assert_eq!(home["recentlyAddedAlbums"].as_array().unwrap().len(), 2);
        assert_eq!(home["recentlyPlayedAlbums"].as_array().unwrap().len(), 2);
        assert_eq!(home["mostPlayedArtists"][0]["name"], "Beta");
        assert_eq!(home["mostPlayedTracks"][0]["title"], "Three");
        assert_eq!(home["mostPlayedTracks"][0]["playCount"], 2);

        // Not the plays of others
        let other = Client::new(&library.ctx);
        let home = json(&other.get("/home"));
        assert_eq!(home["mostPlayedTracks"], json!([]));
    }
}

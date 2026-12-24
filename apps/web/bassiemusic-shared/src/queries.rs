/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Queries of the library for the API. Lists first find the ids of one page and then load
//! everything of those rows, so each list is a fixed number of queries.

use std::collections::HashMap;

use anyhow::Result;
use bsql::{Connection, FromRow, Value};
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;
use crate::context::Context;
use crate::database::{all, all_with, id_literal, id_literals};
use crate::models::{AlbumKind, Codec, ItemType};
use crate::text::search_text;

// Conditions for rows with tracks that are not missing
pub(crate) const VISIBLE_ALBUM: &str =
    "EXISTS (SELECT 1 FROM tracks v WHERE v.album_id = a.id AND v.missing_at IS NULL)";
pub(crate) const VISIBLE_ALBUM_ARTIST: &str = "EXISTS (SELECT 1 FROM album_artists l
    JOIN tracks v ON v.album_id = l.album_id AND v.missing_at IS NULL WHERE l.artist_id = ar.id)";
pub(crate) const VISIBLE_TRACK_ARTIST: &str = "EXISTS (SELECT 1 FROM track_artists l
    JOIN tracks v ON v.id = l.track_id AND v.missing_at IS NULL WHERE l.artist_id = ar.id)";
pub(crate) const VISIBLE_GENRE: &str = "EXISTS (SELECT 1 FROM track_genres l
    JOIN tracks v ON v.id = l.track_id AND v.missing_at IS NULL WHERE l.genre_id = g.id)";

/// The tracks that an artist made or that are on its albums
pub(crate) fn tracks_of_artist(artist_id: &str) -> String {
    format!(
        "t.id IN (SELECT track_id FROM track_artists WHERE artist_id = {artist_id}
            UNION SELECT o.id FROM album_artists l JOIN tracks o ON o.album_id = l.album_id WHERE l.artist_id = {artist_id})"
    )
}

// MARK: ListQuery
/// A query for the ids of a list
pub(crate) struct ListQuery {
    /// The table with its joins
    pub from: String,
    /// The id column
    pub id: &'static str,
    /// The conditions, all of them have to be true
    pub conditions: Vec<String>,
    /// The parameters of the conditions
    pub params: Vec<Value>,
    /// The order, without a join when the total does not need it
    pub order: String,
}

impl ListQuery {
    pub(crate) fn new(from: &str, id: &'static str) -> Self {
        Self {
            from: from.to_string(),
            id,
            conditions: Vec::new(),
            params: Vec::new(),
            order: String::new(),
        }
    }

    /// Only rows with all the words in a column with search text
    pub(crate) fn search(&mut self, column: &str, query: &str) {
        for word in search_text(query).split_whitespace() {
            self.conditions.push(format!("{column} LIKE ? ESCAPE '\\'"));
            self.params.push(format!("%{}%", escape_like(word)).into());
        }
    }

    /// Only rows that the user liked. Without another order the newest like is first.
    pub(crate) fn liked(&mut self, item_type: ItemType, user_id: Uuid) {
        self.from += &format!(
            " JOIN likes l ON l.item_id = {} AND l.item_type = {} AND l.user_id = {} AND l.liked = 1",
            self.id,
            item_type as i64,
            id_literal(user_id)
        );
    }

    fn condition(&self) -> String {
        if self.conditions.is_empty() {
            "1".to_string()
        } else {
            self.conditions.join(" AND ")
        }
    }

    /// The ids of the first rows
    pub(crate) fn first(&self, db: &Connection, limit: i64) -> Result<Vec<Uuid>> {
        self.page(db, 1, limit)
    }

    /// The ids of one page
    pub(crate) fn page(&self, db: &Connection, page: i64, limit: i64) -> Result<Vec<Uuid>> {
        all_with(
            db,
            &format!(
                "SELECT {} FROM {} WHERE {} ORDER BY {} LIMIT {limit} OFFSET {}",
                self.id,
                self.from,
                self.condition(),
                self.order,
                (page - 1) * limit
            ),
            &self.params,
        )
    }

    /// The number of rows
    pub(crate) fn total(&self, db: &Connection) -> Result<i64> {
        Ok(all_with(
            db,
            &format!(
                "SELECT COUNT(*) FROM {} WHERE {}",
                self.from,
                self.condition()
            ),
            &self.params,
        )?[0])
    }
}

/// Escape the wildcards of `LIKE` with a backslash
pub(crate) fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Put rows in the order of their ids, the same id can be there more than once
fn in_order<T: Clone>(ids: &[Uuid], rows: Vec<T>, id: impl Fn(&T) -> Uuid) -> Vec<T> {
    let rows = rows
        .into_iter()
        .map(|row| (id(&row), row))
        .collect::<HashMap<_, _>>();
    ids.iter().filter_map(|id| rows.get(id).cloned()).collect()
}

/// A condition for the likes and pins of a row
fn has_row(table: &str, item_type: ItemType, id: &str, condition: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM {table} WHERE item_type = {} AND item_id = {id}{condition})",
        item_type as i64
    )
}

fn is_liked(item_type: ItemType, id: &str, user_id: Uuid) -> String {
    let user_id = id_literal(user_id);
    has_row(
        "likes",
        item_type,
        id,
        &format!(" AND user_id = {user_id} AND liked = 1"),
    )
}

/// The artists of tracks or albums by their id
fn artist_refs(
    db: &Connection,
    table: &str,
    owner: &str,
    ids: &str,
) -> Result<HashMap<Uuid, Vec<api::ArtistRef>>> {
    let mut artists = HashMap::<Uuid, Vec<api::ArtistRef>>::new();
    for (owner_id, id, name) in all::<(Uuid, Uuid, String)>(
        db,
        format!(
            "SELECT l.{owner}, ar.id, ar.name FROM {table} l JOIN artists ar ON ar.id = l.artist_id
                WHERE l.{owner} IN ({ids}) ORDER BY l.position"
        ),
        (),
    )? {
        artists
            .entry(owner_id)
            .or_default()
            .push(api::ArtistRef { id, name });
    }
    Ok(artists)
}

// MARK: Artists
pub(crate) fn artists(ctx: &Context, user_id: Uuid, ids: &[Uuid]) -> Result<Vec<api::Artist>> {
    let rows = all::<(Uuid, String, String, Option<String>, i64, i64, bool, bool, Timestamp)>(
        &ctx.database,
        format!(
            "SELECT ar.id, ar.name, ar.sort_name, ar.cover_id,
                (SELECT COUNT(DISTINCT l.album_id) FROM album_artists l
                    JOIN tracks t ON t.album_id = l.album_id AND t.missing_at IS NULL WHERE l.artist_id = ar.id),
                (SELECT COUNT(*) FROM tracks t WHERE t.missing_at IS NULL AND {}),
                {}, {}, ar.created_at
            FROM artists ar WHERE ar.id IN ({})",
            tracks_of_artist("ar.id"),
            is_liked(ItemType::Artist, "ar.id", user_id),
            has_row("pins", ItemType::Artist, "ar.id", ""),
            id_literals(ids.iter().copied())
        ),
        (),
    )?
    .into_iter()
    .map(
        |(id, name, sort_name, cover_id, album_count, track_count, liked, pinned, created_at)| {
            api::Artist {
                id,
                name,
                sort_name,
                cover_id,
                album_count,
                track_count,
                liked,
                pinned,
                created_at,
            }
        },
    )
    .collect();
    Ok(in_order(ids, rows, |artist: &api::Artist| artist.id))
}

// MARK: Albums
#[derive(FromRow)]
struct AlbumRow {
    id: Uuid,
    title: String,
    sort_title: String,
    artist: String,
    kind: AlbumKind,
    date: Option<String>,
    year: Option<i64>,
    compilation: bool,
    cover_id: Option<String>,
    disc_count: i64,
    track_count: i64,
    catalog_track_count: i64,
    duration_ms: i64,
    explicit: bool,
    liked: bool,
    pinned: bool,
    created_at: Timestamp,
}

pub(crate) fn albums(ctx: &Context, user_id: Uuid, ids: &[Uuid]) -> Result<Vec<api::Album>> {
    let literals = id_literals(ids.iter().copied());
    let mut artists = artist_refs(&ctx.database, "album_artists", "album_id", &literals)?;
    let rows = all::<AlbumRow>(
        &ctx.database,
        format!(
            "SELECT a.id, a.title, a.sort_title, a.artist, a.kind, a.date, a.year, a.compilation, a.cover_id,
                COUNT(DISTINCT t.disc), COUNT(t.id), COALESCE(SUM(t.catalog), 0), COALESCE(SUM(t.duration_ms), 0), COALESCE(MAX(t.explicit), 0),
                {}, {}, a.created_at
            FROM albums a LEFT JOIN tracks t ON t.album_id = a.id AND t.missing_at IS NULL
            WHERE a.id IN ({literals}) GROUP BY a.id",
            is_liked(ItemType::Album, "a.id", user_id),
            has_row("pins", ItemType::Album, "a.id", ""),
        ),
        (),
    )?
    .into_iter()
    .map(|row| api::Album {
        id: row.id,
        title: row.title,
        sort_title: row.sort_title,
        artist: row.artist,
        artists: artists.remove(&row.id).unwrap_or_default(),
        kind: row.kind.into(),
        date: row.date,
        year: row.year,
        compilation: row.compilation,
        cover_id: row.cover_id,
        disc_count: row.disc_count,
        track_count: row.track_count,
        catalog_track_count: row.catalog_track_count,
        duration_ms: row.duration_ms,
        explicit: row.explicit,
        liked: row.liked,
        pinned: row.pinned,
        created_at: row.created_at,
    })
    .collect();
    Ok(in_order(ids, rows, |album: &api::Album| album.id))
}

// MARK: Tracks
#[derive(FromRow)]
struct TrackRow {
    id: Uuid,
    album_id: Uuid,
    album: String,
    title: String,
    artist: String,
    disc: i64,
    track: i64,
    duration_ms: i64,
    codec: Codec,
    size: i64,
    explicit: bool,
    cover_id: Option<String>,
    play_count: i64,
    liked: bool,
    local: bool,
    remote: bool,
    catalog: bool,
    replay_gain_db: Option<f64>,
    created_at: Timestamp,
}

pub(crate) fn tracks(ctx: &Context, user_id: Uuid, ids: &[Uuid]) -> Result<Vec<api::Track>> {
    let is_online = ctx.is_remote_online();
    let mut tracks = Vec::new();
    // A queue or playlist can have thousands of tracks
    for ids in ids.chunks(1000) {
        let literals = id_literals(ids.iter().copied());
        let mut artists = artist_refs(&ctx.database, "track_artists", "track_id", &literals)?;
        let rows = all::<TrackRow>(
            &ctx.database,
            format!(
                "SELECT t.id, t.album_id, a.title, t.title, t.artist, t.disc, t.track, t.duration_ms, t.codec, t.size,
                    COALESCE(t.explicit, 0), COALESCE(t.cover_id, a.cover_id),
                    (SELECT COUNT(*) FROM plays WHERE track_id = t.id AND user_id = {}), {},
                    t.path IS NOT NULL AND t.missing_at IS NULL, t.remote, t.catalog,
                    CAST(json_extract(t.metadata, '$.trackGainDb') AS REAL), t.created_at
                FROM tracks t JOIN albums a ON a.id = t.album_id WHERE t.id IN ({literals})",
                id_literal(user_id),
                is_liked(ItemType::Track, "t.id", user_id),
            ),
            (),
        )?
        .into_iter()
        .map(|row| api::Track {
            id: row.id,
            album_id: row.album_id,
            album: row.album,
            title: row.title,
            artist: row.artist,
            artists: artists.remove(&row.id).unwrap_or_default(),
            disc: row.disc,
            track: row.track,
            duration_ms: row.duration_ms,
            codec: row.codec.into(),
            size: row.size,
            explicit: row.explicit,
            cover_id: row.cover_id,
            play_count: row.play_count,
            liked: row.liked,
            available: row.local || (row.remote && !row.catalog && is_online),
            catalog: row.catalog && !row.local,
            local: row.local,
            replay_gain_db: row.replay_gain_db,
            created_at: row.created_at,
        })
        .collect();
        tracks.extend(in_order(ids, rows, |track: &api::Track| track.id));
    }
    Ok(tracks)
}

// MARK: Genres
pub(crate) fn genres(ctx: &Context, ids: &[Uuid]) -> Result<Vec<api::Genre>> {
    let rows = all::<(Uuid, String, i64, i64)>(
        &ctx.database,
        format!(
            "SELECT g.id, g.name, COUNT(DISTINCT t.album_id), COUNT(t.id) FROM genres g
                LEFT JOIN track_genres l ON l.genre_id = g.id
                LEFT JOIN tracks t ON t.id = l.track_id AND t.missing_at IS NULL
                WHERE g.id IN ({}) GROUP BY g.id",
            id_literals(ids.iter().copied())
        ),
        (),
    )?
    .into_iter()
    .map(|(id, name, album_count, track_count)| api::Genre {
        id,
        name,
        album_count,
        track_count,
    })
    .collect();
    Ok(in_order(ids, rows, |genre: &api::Genre| genre.id))
}

// MARK: Playlists
pub(crate) fn playlists(ctx: &Context, user_id: Uuid, ids: &[Uuid]) -> Result<Vec<api::Playlist>> {
    let literals = id_literals(ids.iter().copied());
    let mut covers = HashMap::<Uuid, Vec<String>>::new();
    for (playlist_id, cover_id, _) in all::<(Uuid, String, i64)>(
        &ctx.database,
        format!(
            "SELECT pt.playlist_id, COALESCE(t.cover_id, a.cover_id) AS cover, MIN(pt.position) AS first
                FROM playlist_tracks pt JOIN tracks t ON t.id = pt.track_id JOIN albums a ON a.id = t.album_id
                WHERE pt.playlist_id IN ({literals}) AND cover IS NOT NULL
                GROUP BY pt.playlist_id, cover ORDER BY pt.playlist_id, first"
        ),
        (),
    )? {
        let covers = covers.entry(playlist_id).or_default();
        if covers.len() < 4 {
            covers.push(cover_id);
        }
    }
    let rows = all::<(Uuid, Uuid, String, String, bool, i64, i64, bool, bool, Timestamp, Timestamp)>(
        &ctx.database,
        format!(
            "SELECT p.id, p.user_id, {}, p.name, p.public, COUNT(t.id),
                COALESCE(SUM(t.duration_ms), 0), {}, {}, p.created_at, p.updated_at
            FROM playlists p
                LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id LEFT JOIN tracks t ON t.id = pt.track_id
            WHERE p.id IN ({literals}) GROUP BY p.id",
            ctx.playlist_owner,
            is_liked(ItemType::Playlist, "p.id", user_id),
            has_row("pins", ItemType::Playlist, "p.id", ""),
        ),
        (),
    )?
    .into_iter()
    .map(
        |(id, user_id, user_name, name, public, track_count, duration_ms, liked, pinned, created_at, updated_at)| {
            api::Playlist {
                id,
                user_id,
                user_name,
                name,
                public,
                cover_ids: covers.remove(&id).unwrap_or_default(),
                track_count,
                duration_ms,
                liked,
                pinned,
                created_at,
                updated_at,
            }
        },
    )
    .collect();
    Ok(in_order(ids, rows, |playlist: &api::Playlist| playlist.id))
}

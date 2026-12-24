/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Import the playlists, saved library and streaming history of the data that Spotify gives a user
//! with "Download your data". Each file of the export is imported on its own. What is not in the
//! library is queued: the metadata sync looks it up in the catalogs, adds it as catalog tracks and
//! then likes it, adds it to its playlist or adds its plays.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use serde::Deserialize;
use sha2::Sha256;
use uuid::Uuid;

use crate::covers::Covers;
use crate::database::{all, change, find_by};
use crate::library::{BATCH_SIZE, Changes, Revisions};
use crate::metadata::{MAX_FAILURES, Source, TrackQuery, import_album, import_releases};
use crate::models::{Artist, ItemType, Playlist};
use crate::scanner::{Scanner, refresh_albums};
use crate::text::{base_identity, identity};
use crate::user_data::{
    Like, MAX_TRACKS, Play, find_playlist, playlist_track_ids, save_like, save_playlist, save_plays,
};

/// A stream counts as a play from this long, when the duration of the track is unknown
const MIN_PLAYED_MS: i64 = 30_000;
/// A stream counts as a play when half of the track or this long is listened
const MAX_NEEDED_MS: i64 = 4 * 60 * 1000;
/// Shorter streams of tracks that are not in the library are skips, which are not looked up
const MIN_QUEUED_MS: i64 = 10_000;
const MAX_PLAYLIST_NAME: usize = 128;
/// Items that the catalogs don't know are looked up again after this time
const RETRY_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Items of which the lookup failed are looked up again after this time
const RETRY_FAILED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

// MARK: Files
/// A file of the export of Spotify
#[derive(Deserialize)]
#[serde(untagged)]
pub enum ExportFile {
    /// `Playlist1.json`
    Playlists {
        /// The playlists
        playlists: Vec<ExportPlaylist>,
    },
    /// `YourLibrary.json`
    Library {
        /// Saved tracks
        tracks: Vec<LibraryTrack>,
        /// Saved albums
        #[serde(default)]
        albums: Vec<LibraryAlbum>,
        /// Followed artists
        #[serde(default)]
        artists: Vec<LibraryArtist>,
    },
    /// `Streaming_History_Audio_*.json` of the extended streaming history
    ExtendedHistory(Vec<ExtendedStream>),
    /// `StreamingHistory_music_*.json` of the account data
    History(Vec<Stream>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct ExportPlaylist {
    name: String,
    #[serde(default)]
    items: Vec<PlaylistItem>,
}

#[derive(Deserialize)]
#[allow(missing_docs)]
pub struct PlaylistItem {
    track: Option<PlaylistTrack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct PlaylistTrack {
    track_name: String,
    artist_name: String,
    album_name: String,
    track_uri: Option<String>,
}

#[derive(Deserialize)]
#[allow(missing_docs)]
pub struct LibraryTrack {
    artist: String,
    album: String,
    track: String,
    uri: Option<String>,
}

#[derive(Deserialize)]
#[allow(missing_docs)]
pub struct LibraryAlbum {
    artist: String,
    album: String,
}

#[derive(Deserialize)]
#[allow(missing_docs)]
pub struct LibraryArtist {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct Stream {
    /// When it stopped in UTC, like `2026-05-17 13:45`
    end_time: String,
    artist_name: String,
    track_name: String,
    ms_played: i64,
}

#[derive(Deserialize)]
#[allow(missing_docs)]
pub struct ExtendedStream {
    /// When it stopped
    ts: Timestamp,
    ms_played: i64,
    master_metadata_track_name: Option<String>,
    master_metadata_album_artist_name: Option<String>,
    master_metadata_album_album_name: Option<String>,
    spotify_track_uri: Option<String>,
}

/// What an import added
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportResult {
    /// New or changed playlists
    pub playlists: usize,
    /// New likes
    pub likes: usize,
    /// New plays
    pub plays: usize,
    /// Tracks, albums and artists that are not in the library, which are looked up in the catalogs
    pub queued: usize,
}

/// Whether a file of the export can be imported, by its name
pub fn is_export_file(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
    };
    stem == "YourLibrary"
        || numbered("Playlist")
        || numbered("StreamingHistory_music_")
        || stem.starts_with("Streaming_History_Audio_")
}

// MARK: Matching
/// The id of a track and its duration in ms
type FoundTrack = (Uuid, i64);

/// A track of an artist that a track of Spotify can be
struct Candidate {
    id: Uuid,
    /// The base identities of its title and album
    title: String,
    album: String,
    catalog: bool,
    duration_ms: i64,
}

/// The music of an artist in the library
#[derive(Default)]
struct ArtistMusic {
    id: Option<Uuid>,
    tracks: Vec<Candidate>,
    /// With the base identities of their titles
    albums: Vec<(Uuid, String)>,
}

/// Finds music in the library by its names, or tracks by their `SPOTIFY_TRACK_ID` tag. It loads the
/// music of an artist when it is first needed.
struct Matcher<'a> {
    db: &'a Connection,
    spotify_ids: Option<HashMap<String, FoundTrack>>,
    artists: HashMap<String, ArtistMusic>,
}

impl<'a> Matcher<'a> {
    fn new(db: &'a Connection) -> Self {
        Self {
            db,
            spotify_ids: None,
            artists: HashMap::new(),
        }
    }

    /// Load the music again, after the library changed
    fn forget(&mut self) {
        self.spotify_ids = None;
        self.artists.clear();
    }

    fn music(&mut self, artist: &str) -> Result<&ArtistMusic> {
        let key = identity(&[artist]);
        if !self.artists.contains_key(&key) {
            let music = load_music(self.db, &key)?;
            self.artists.insert(key.clone(), music);
        }
        Ok(&self.artists[&key])
    }

    /// A track by the artist, the one on the same album and with a file wins
    fn track(
        &mut self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        spotify_id: Option<&str>,
    ) -> Result<Option<FoundTrack>> {
        if let Some(spotify_id) = spotify_id {
            if self.spotify_ids.is_none() {
                self.spotify_ids = Some(load_spotify_ids(self.db)?);
            }
            if let Some(found) = self
                .spotify_ids
                .as_ref()
                .and_then(|ids| ids.get(spotify_id))
            {
                return Ok(Some(*found));
            }
        }
        let (title, album) = (base_identity(title), album.map(base_identity));
        Ok(self
            .music(artist)?
            .tracks
            .iter()
            .filter(|candidate| candidate.title == title)
            .min_by_key(|candidate| (album.as_ref() != Some(&candidate.album), candidate.catalog))
            .map(|candidate| (candidate.id, candidate.duration_ms)))
    }

    fn album(&mut self, title: &str, artist: &str) -> Result<Option<Uuid>> {
        let title = base_identity(title);
        Ok(self
            .music(artist)?
            .albums
            .iter()
            .find(|(_, other)| *other == title)
            .map(|(id, _)| *id))
    }

    fn artist(&mut self, name: &str) -> Result<Option<Uuid>> {
        Ok(self.music(name)?.id)
    }

    /// The track, album or artist of a queued item
    fn item(&mut self, item: &QueueItem) -> Result<Option<Uuid>> {
        Ok(match item.item_type {
            ItemType::Track => self
                .track(
                    &item.title,
                    &item.artist,
                    item.album.as_deref(),
                    item.spotify_id.as_deref(),
                )?
                .map(|(id, _)| id),
            ItemType::Album => self.album(&item.title, &item.artist)?,
            _ => self.artist(&item.title)?,
        })
    }
}

/// The tracks of an artist and of their albums, and their albums
fn load_music(db: &Connection, artist_identity: &str) -> Result<ArtistMusic> {
    let Some(artist) = find_by::<Artist>(db, "identity", artist_identity.to_string())? else {
        return Ok(ArtistMusic::default());
    };
    let tracks = all::<(Uuid, String, String, bool, i64)>(
        db,
        "SELECT t.id, t.title, a.title, t.catalog, t.duration_ms FROM tracks t JOIN albums a ON a.id = t.album_id
            WHERE t.missing_at IS NULL AND (t.id IN (SELECT track_id FROM track_artists WHERE artist_id = ?1)
                OR t.album_id IN (SELECT album_id FROM album_artists WHERE artist_id = ?1))",
        artist.id,
    )?
    .into_iter()
    .map(|(id, title, album, catalog, duration_ms)| Candidate {
        id,
        title: base_identity(&title),
        album: base_identity(&album),
        catalog,
        duration_ms,
    })
    .collect();
    let albums = all::<(Uuid, String)>(
        db,
        "SELECT a.id, a.title FROM albums a JOIN album_artists l ON l.album_id = a.id WHERE l.artist_id = ?",
        artist.id,
    )?
    .into_iter()
    .map(|(id, title)| (id, base_identity(&title)))
    .collect();
    Ok(ArtistMusic {
        id: Some(artist.id),
        tracks,
        albums,
    })
}

fn load_spotify_ids(db: &Connection) -> Result<HashMap<String, FoundTrack>> {
    Ok(all::<(String, Uuid, i64)>(
        db,
        "SELECT json_extract(metadata, '$.extra.SPOTIFY_TRACK_ID[0]') AS spotify_id, id, duration_ms
            FROM tracks WHERE missing_at IS NULL AND spotify_id IS NOT NULL",
        (),
    )?
    .into_iter()
    .map(|(spotify_id, id, duration_ms)| (spotify_id, (id, duration_ms)))
    .collect())
}

/// The id of a `spotify:track:` URI, which is base62, as it goes in the URLs of the Spotify API
fn spotify_id(uri: Option<&str>) -> Option<String> {
    uri?.strip_prefix("spotify:track:")
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .map(str::to_string)
}

// MARK: Import
/// An item of an import that is not in the library yet
struct QueueItem {
    action: &'static str,
    item_type: ItemType,
    artist: String,
    album: Option<String>,
    /// Of the track or album, or the name of the artist
    title: String,
    spotify_id: Option<String>,
    playlist_id: Option<Uuid>,
    position: Option<i64>,
    played_at: Option<Timestamp>,
    ms_played: Option<i64>,
    /// What it already is, for the tracks of a playlist
    item_id: Option<Uuid>,
}

impl Default for QueueItem {
    fn default() -> Self {
        Self {
            action: "like",
            item_type: ItemType::Track,
            artist: String::new(),
            album: None,
            title: String::new(),
            spotify_id: None,
            playlist_id: None,
            position: None,
            played_at: None,
            ms_played: None,
            item_id: None,
        }
    }
}

impl QueueItem {
    /// The same for all the items that are the same music
    fn lookup(&self) -> String {
        match self.item_type {
            ItemType::Track => format!(
                "track|{}|{}",
                identity(&[&self.artist]),
                base_identity(&self.title)
            ),
            ItemType::Album => format!(
                "album|{}|{}",
                identity(&[&self.artist]),
                base_identity(&self.title)
            ),
            _ => format!("artist|{}", identity(&[&self.title])),
        }
    }

    /// Unique for the user, so importing a file again adds nothing
    fn key(&self, lookup: &str) -> String {
        match self.action {
            "playlist" => format!(
                "playlist|{}|{}|{lookup}",
                self.playlist_id
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                self.position.unwrap_or_default()
            ),
            "play" => format!(
                "play|{}|{lookup}",
                self.played_at.map_or(0, |time| time.as_second() / 60)
            ),
            _ => format!("like|{lookup}"),
        }
    }
}

/// A stream of a history file
struct Streamed {
    ended_at: Timestamp,
    ms_played: i64,
    artist: String,
    album: Option<String>,
    title: String,
    spotify_id: Option<String>,
}

/// Import a file of the export for a user. Importing it again adds nothing new.
pub fn import(db: &Connection, user_id: Uuid, file: ExportFile) -> Result<ImportResult> {
    let mut matcher = Matcher::new(db);
    let mut result = ImportResult::default();
    let mut queue = Vec::new();
    match file {
        ExportFile::Playlists { playlists } => {
            for playlist in playlists {
                let tracks = playlist
                    .items
                    .into_iter()
                    .filter_map(|item| item.track)
                    .collect::<Vec<_>>();
                let mut found = Vec::new();
                for track in &tracks {
                    found.push(matcher.track(
                        &track.track_name,
                        &track.artist_name,
                        Some(&track.album_name),
                        spotify_id(track.track_uri.as_deref()).as_deref(),
                    )?);
                }
                let track_ids = found
                    .iter()
                    .flatten()
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>();
                let (playlist_id, changed) =
                    import_playlist(db, user_id, &playlist.name, &track_ids)?;
                result.playlists += usize::from(changed);
                // Also the tracks that it has, so the found ones go after them
                for (position, (track, found)) in tracks.into_iter().zip(found).enumerate() {
                    queue.push(QueueItem {
                        action: "playlist",
                        item_type: ItemType::Track,
                        spotify_id: spotify_id(track.track_uri.as_deref()),
                        artist: track.artist_name,
                        album: Some(track.album_name),
                        title: track.track_name,
                        playlist_id: Some(playlist_id),
                        position: Some(position as i64),
                        item_id: found.map(|(id, _)| id),
                        ..Default::default()
                    });
                }
            }
        }
        ExportFile::Library {
            tracks,
            albums,
            artists,
        } => {
            let mut likes = Vec::new();
            for track in tracks {
                let spotify_id = spotify_id(track.uri.as_deref());
                match matcher.track(
                    &track.track,
                    &track.artist,
                    Some(&track.album),
                    spotify_id.as_deref(),
                )? {
                    Some((id, _)) => likes.push((ItemType::Track, id)),
                    None => queue.push(QueueItem {
                        action: "like",
                        item_type: ItemType::Track,
                        artist: track.artist,
                        album: Some(track.album),
                        title: track.track,
                        spotify_id,
                        ..Default::default()
                    }),
                }
            }
            for album in albums {
                match matcher.album(&album.album, &album.artist)? {
                    Some(id) => likes.push((ItemType::Album, id)),
                    None => queue.push(QueueItem {
                        action: "like",
                        item_type: ItemType::Album,
                        artist: album.artist,
                        title: album.album,
                        ..Default::default()
                    }),
                }
            }
            for artist in artists {
                match matcher.artist(&artist.name)? {
                    Some(id) => likes.push((ItemType::Artist, id)),
                    None => queue.push(QueueItem {
                        action: "like",
                        item_type: ItemType::Artist,
                        artist: artist.name.clone(),
                        title: artist.name,
                        ..Default::default()
                    }),
                }
            }
            result.likes = import_likes(db, user_id, &likes)?;
        }
        ExportFile::ExtendedHistory(streams) => {
            let streams = streams
                .into_iter()
                .filter_map(|stream| {
                    Some(Streamed {
                        ended_at: stream.ts,
                        ms_played: stream.ms_played,
                        artist: stream.master_metadata_album_artist_name?,
                        album: stream.master_metadata_album_album_name,
                        title: stream.master_metadata_track_name?,
                        spotify_id: spotify_id(stream.spotify_track_uri.as_deref()),
                    })
                })
                .collect();
            result.plays = import_streams(db, user_id, &mut matcher, &mut queue, streams)?;
        }
        ExportFile::History(streams) => {
            let streams = streams
                .into_iter()
                .filter_map(|stream| {
                    let ended_at = format!("{}:00Z", stream.end_time.replacen(' ', "T", 1));
                    Some(Streamed {
                        ended_at: ended_at.parse().ok()?,
                        ms_played: stream.ms_played,
                        artist: stream.artist_name,
                        album: None,
                        title: stream.track_name,
                        spotify_id: None,
                    })
                })
                .collect();
            result.plays = import_streams(db, user_id, &mut matcher, &mut queue, streams)?;
        }
    }
    result.queued = enqueue(db, user_id, &queue)?;
    Ok(result)
}

/// Add the tracks to the playlist of the user with the name, which is created when needed.
/// Returns its id and whether it changed.
fn import_playlist(
    db: &Connection,
    user_id: Uuid,
    name: &str,
    track_ids: &[Uuid],
) -> Result<(Uuid, bool)> {
    let name = name.trim();
    let name = if name.is_empty() { "Spotify" } else { name };
    let name = name.chars().take(MAX_PLAYLIST_NAME).collect::<String>();
    let existing = db.query_first::<Playlist>(
        format!(
            "SELECT {} FROM playlists WHERE user_id = ? AND name = ? ORDER BY created_at LIMIT 1",
            Playlist::columns()
        ),
        (user_id, name.clone()),
    )?;
    change(db, |db, revisions| {
        let (playlist, mut ids) = match existing {
            Some(playlist) => {
                let ids = playlist_track_ids(db, playlist.id)?;
                (playlist, Some(ids))
            }
            None => (
                Playlist {
                    id: Uuid::now_v7(),
                    user_id,
                    name,
                    public: false,
                    revision: 0,
                    created_at: revisions.now,
                    updated_at: revisions.now,
                },
                None,
            ),
        };
        let id = playlist.id;
        // A second import only adds the tracks that are not in it yet
        let is_new = ids.is_none();
        let ids = ids.get_or_insert_default();
        let old_len = ids.len();
        for track_id in track_ids {
            if (is_new || !ids.contains(track_id)) && ids.len() < MAX_TRACKS {
                ids.push(*track_id);
            }
        }
        if !is_new && ids.len() == old_len {
            return Ok((id, false));
        }
        let playlist = Playlist {
            updated_at: revisions.now,
            ..playlist
        };
        save_playlist(db, revisions, playlist, Some(ids))?;
        Ok((id, true))
    })
}

/// Like the items, returns the number of new likes
fn import_likes(db: &Connection, user_id: Uuid, items: &[(ItemType, Uuid)]) -> Result<usize> {
    change(db, |db, revisions| {
        let mut count = 0;
        for (item_type, item_id) in items {
            let is_liked = db.query_some::<bool>(
                "SELECT EXISTS (SELECT 1 FROM likes WHERE user_id = ? AND item_type = ? AND item_id = ? AND liked = 1)",
                (user_id, *item_type, *item_id),
            )?;
            if is_liked {
                continue;
            }
            let like = Like {
                item_type: *item_type,
                item_id: *item_id,
                liked: true,
                updated_at: revisions.now,
            };
            save_like(db, revisions, user_id, like)?;
            count += 1;
        }
        Ok(count)
    })
}

/// Whether a stream of a track counts as a play
fn counts_as_play(ms_played: i64, duration_ms: i64) -> bool {
    let needed = if duration_ms > 0 {
        (duration_ms / 2).min(MAX_NEEDED_MS)
    } else {
        MIN_PLAYED_MS
    };
    ms_played >= needed
}

/// Add the streams of tracks in the library that count as plays and queue the others, returns the
/// number of new plays
fn import_streams(
    db: &Connection,
    user_id: Uuid,
    matcher: &mut Matcher,
    queue: &mut Vec<QueueItem>,
    streams: Vec<Streamed>,
) -> Result<usize> {
    let mut plays = Vec::new();
    for stream in streams {
        match matcher.track(
            &stream.title,
            &stream.artist,
            stream.album.as_deref(),
            stream.spotify_id.as_deref(),
        )? {
            Some((track_id, duration_ms)) => {
                if counts_as_play(stream.ms_played, duration_ms) {
                    plays.push(Play {
                        id: play_id(user_id, stream.ended_at, track_id),
                        track_id,
                        played_at: stream.ended_at,
                    });
                }
            }
            None if stream.ms_played >= MIN_QUEUED_MS => queue.push(QueueItem {
                action: "play",
                item_type: ItemType::Track,
                artist: stream.artist,
                album: stream.album,
                title: stream.title,
                spotify_id: stream.spotify_id,
                played_at: Some(stream.ended_at),
                ms_played: Some(stream.ms_played),
                ..Default::default()
            }),
            None => {}
        }
    }
    let count_plays =
        || db.query_some::<i64>("SELECT COUNT(*) FROM plays WHERE user_id = ?", user_id);
    let before = count_plays()?;
    for plays in plays.chunks(BATCH_SIZE) {
        change(db, |db, revisions| {
            save_plays(db, revisions, user_id, plays.to_vec())
        })?;
    }
    Ok((count_plays()? - before) as usize)
}

/// The same id for the same play, so importing it again or from the other history adds nothing.
/// The minute is used, as the history of the account data has no seconds.
fn play_id(user_id: Uuid, ended_at: Timestamp, track_id: Uuid) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(user_id.into_bytes());
    hash.update((ended_at.as_second() / 60).to_be_bytes());
    hash.update(track_id.into_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    // A custom version 8 UUID
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

// MARK: Queue
/// Add the items to the queue, returns the number of new items that are not in the library
fn enqueue(db: &Connection, user_id: Uuid, items: &[QueueItem]) -> Result<usize> {
    let now = Timestamp::now();
    let mut queued = 0;
    for items in items.chunks(BATCH_SIZE) {
        db.transaction(|db| -> Result<()> {
            for item in items {
                let lookup = item.lookup();
                let inserted = db.execute(
                    "INSERT INTO import_queue (user_id, key, action, item_type, lookup, artist, album, title,
                        spotify_id, playlist_id, position, played_at, ms_played, item_id, created_at)
                        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
                    (
                        user_id,
                        item.key(&lookup),
                        item.action.to_string(),
                        item.item_type,
                        lookup,
                        item.artist.clone(),
                        item.album.clone(),
                        item.title.clone(),
                        item.spotify_id.clone(),
                        item.playlist_id,
                        item.position,
                        item.played_at,
                        item.ms_played,
                        item.item_id,
                        now,
                    ),
                )?;
                if item.item_id.is_none() {
                    queued += inserted.affected_rows as usize;
                }
            }
            Ok(())
        })?;
    }
    Ok(queued)
}

/// The number of queued items of a user that are not found yet
pub fn queued_count(db: &Connection, user_id: Uuid) -> Result<i64> {
    Ok(db.query_some(
        "SELECT COUNT(*) FROM import_queue WHERE user_id = ? AND item_id IS NULL",
        user_id,
    )?)
}

/// Look up the queued items in the catalogs, add them as catalog tracks and do their actions. Items
/// that the catalogs don't know are looked up again later. Returns the number of found lookups.
pub(crate) fn resolve_queue(
    db: &Connection,
    covers: &Covers,
    scanner: &Scanner,
    sources: &[&dyn Source],
) -> Result<usize> {
    let lookups = all::<(
        String,
        ItemType,
        String,
        Option<String>,
        String,
        Option<String>,
    )>(
        db,
        "SELECT lookup, item_type, artist, MAX(album), title, MAX(spotify_id) FROM import_queue
            WHERE item_id IS NULL AND (checked_at IS NULL OR checked_at < ?)
            GROUP BY lookup ORDER BY MIN(id)",
        Timestamp::now() - RETRY_AFTER,
    )?;
    let mut matcher = Matcher::new(db);
    let mut changes = Changes::default();
    let (mut found, mut failures) = (0, 0);
    for (lookup, item_type, artist, album, title, spotify_id) in lookups {
        let item = QueueItem {
            item_type,
            artist,
            album,
            title,
            spotify_id,
            ..Default::default()
        };
        match resolve(
            db,
            covers,
            scanner,
            &mut changes,
            &mut matcher,
            sources,
            &item,
        ) {
            Ok(Some(item_id)) => {
                failures = 0;
                found += 1;
                apply(db, &lookup, item_type, item_id)?;
            }
            Ok(None) => {
                failures = 0;
                db.execute(
                    "UPDATE import_queue SET checked_at = ? WHERE lookup = ? AND item_id IS NULL",
                    (Timestamp::now(), lookup),
                )?;
            }
            Err(error) => {
                // It is looked up again after a day, so an item that always fails doesn't block
                // the ones after it
                log::warn!(
                    "Can't look up {:?} of {:?}: {error:#}",
                    item.title,
                    item.artist
                );
                db.execute(
                    "UPDATE import_queue SET checked_at = ? WHERE lookup = ? AND item_id IS NULL",
                    (Timestamp::now() - RETRY_AFTER + RETRY_FAILED_AFTER, lookup),
                )?;
                failures += 1;
                if failures == MAX_FAILURES {
                    break;
                }
            }
        }
        // The new albums are shown with their details while the others are looked up
        if !changes.albums.is_empty() {
            refresh_albums(db, &changes)?;
            changes = Changes::default();
        }
    }
    Ok(found)
}

/// Find a queued item in the library, else in the catalogs, which adds it to the library
fn resolve(
    db: &Connection,
    covers: &Covers,
    scanner: &Scanner,
    changes: &mut Changes,
    matcher: &mut Matcher,
    sources: &[&dyn Source],
    item: &QueueItem,
) -> Result<Option<Uuid>> {
    if let Some(id) = matcher.item(item)? {
        return Ok(Some(id));
    }
    for source in sources {
        let mut track_id = None;
        match item.item_type {
            ItemType::Track => {
                let query = TrackQuery {
                    artist: &item.artist,
                    title: &item.title,
                    album: item.album.as_deref(),
                    spotify_id: item.spotify_id.as_deref(),
                };
                let Some((album_id, id)) = source.find_track(&query)? else {
                    continue;
                };
                track_id = Some(id);
                import_source_album(db, covers, scanner, changes, *source, &album_id)?;
            }
            ItemType::Album => {
                let Some(album_id) = source.find_album(&item.artist, &item.title)? else {
                    continue;
                };
                import_source_album(db, covers, scanner, changes, *source, &album_id)?;
            }
            _ => {
                let Some(artist) = source.find_artist(&item.title)? else {
                    continue;
                };
                import_releases(db, covers, scanner, changes, *source, &item.title, &artist)?;
            }
        }
        matcher.forget();
        if let Some(id) = matcher.item(item)? {
            return Ok(Some(id));
        }
        // A track of which the catalog writes the artist or title in another way
        if let Some(track_id) = track_id
            && let Some(id) = db.query_first::<Uuid>(
                format!(
                    "SELECT id FROM tracks WHERE json_extract(metadata, '$.extra.{}[0]') = ?",
                    source.track_id_tag()
                ),
                track_id,
            )?
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn import_source_album(
    db: &Connection,
    covers: &Covers,
    scanner: &Scanner,
    changes: &mut Changes,
    source: &dyn Source,
    album_id: &str,
) -> Result<()> {
    if let Some(album) = source.album(album_id)? {
        import_album(db, covers, scanner, changes, source.track_id_tag(), &album)?;
    }
    Ok(())
}

/// Do the actions of the queued items of a lookup with the track, album or artist that it became
fn apply(db: &Connection, lookup: &str, item_type: ItemType, item_id: Uuid) -> Result<()> {
    change(db, |db, revisions| {
        let items = all::<(
            i64,
            Uuid,
            String,
            Option<Uuid>,
            Option<i64>,
            Option<Timestamp>,
            Option<i64>,
            Timestamp,
        )>(
            db,
            "SELECT id, user_id, action, playlist_id, position, played_at, ms_played, created_at
                FROM import_queue WHERE lookup = ? AND item_id IS NULL ORDER BY id",
            lookup.to_string(),
        )?;
        let duration_ms = db
            .query_first::<i64>("SELECT duration_ms FROM tracks WHERE id = ?", item_id)?
            .unwrap_or_default();
        for (id, user_id, action, playlist_id, position, played_at, ms_played, created_at) in items
        {
            match (action.as_str(), playlist_id, position, played_at) {
                ("playlist", Some(playlist_id), Some(position), _) => {
                    insert_into_playlist(db, revisions, playlist_id, position, item_id)?;
                }
                ("play", _, _, Some(played_at))
                    if counts_as_play(ms_played.unwrap_or_default(), duration_ms) =>
                {
                    let play = Play {
                        id: play_id(user_id, played_at, item_id),
                        track_id: item_id,
                        played_at,
                    };
                    save_plays(db, revisions, user_id, vec![play])?;
                }
                // An unlike after the import wins
                ("like", ..) => {
                    let like = Like {
                        item_type,
                        item_id,
                        liked: true,
                        updated_at: created_at,
                    };
                    save_like(db, revisions, user_id, like)?;
                }
                _ => {}
            }
            db.execute(
                "UPDATE import_queue SET item_id = ? WHERE id = ?",
                (item_id, id),
            )?;
        }
        // Only the items of the playlists are needed after this
        db.execute(
            "DELETE FROM import_queue WHERE lookup = ? AND action != 'playlist' AND item_id IS NOT NULL",
            lookup.to_string(),
        )?;
        Ok(())
    })
}

/// Insert a found track of a playlist after the track of the item before it
fn insert_into_playlist(
    db: &Connection,
    revisions: &mut Revisions,
    playlist_id: Uuid,
    position: i64,
    track_id: Uuid,
) -> Result<()> {
    let Some(playlist) = find_playlist(db, playlist_id)? else {
        return Ok(());
    };
    let mut ids = playlist_track_ids(db, playlist_id)?;
    // A playlist that is imported again with other positions queues its missing tracks again
    if ids.len() >= MAX_TRACKS || ids.contains(&track_id) {
        return Ok(());
    }
    let before = all::<Uuid>(
        db,
        "SELECT item_id FROM import_queue WHERE playlist_id = ? AND position < ? AND item_id IS NOT NULL
            ORDER BY position DESC, id DESC",
        (playlist_id, position),
    )?;
    let index = before
        .iter()
        .find_map(|before| ids.iter().position(|id| id == before))
        .map_or(0, |index| index + 1);
    ids.insert(index, track_id);
    let playlist = Playlist {
        updated_at: revisions.now,
        ..playlist
    };
    save_playlist(db, revisions, playlist, Some(&ids))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use small_web_framework::prelude::Status;

    use crate::test_utils::{Client, TestClient, TestLibrary, json};

    fn import(client: &Client, file: &Value) -> Value {
        json(&client.post(&format!("/users/{}/spotify-import", client.user.id), file))
    }

    fn counts(playlists: i64, likes: i64, plays: i64, queued: i64) -> Value {
        json!({ "playlists": playlists, "likes": likes, "plays": plays, "queued": queued })
    }

    #[test]
    fn test_playlists() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let track = |title: &str, artist: &str, album: &str| {
            json!({ "track": { "trackName": title, "artistName": artist, "albumName": album,
                "trackUri": "spotify:track:x" } })
        };
        let playlist = |items: Vec<Value>| json!({ "playlists": [{ "name": "Mix", "lastModifiedDate": "2026-01-01", "items": items }] });
        let file = playlist(vec![
            track("One", "Alpha", "First"),
            track("Three - Remastered", "Beta", "Second"),
            track("Nope", "Gamma", "Third"),
            json!({ "track": null, "episode": {} }),
        ]);
        assert_eq!(import(&client, &file), counts(1, 0, 0, 1));
        // Again it adds nothing, a changed playlist only the new tracks
        assert_eq!(import(&client, &file), counts(0, 0, 0, 0));
        let file = playlist(vec![
            track("Two", "Alpha", "First"),
            track("One", "Alpha", "First"),
        ]);
        assert_eq!(import(&client, &file), counts(1, 0, 0, 0));

        let playlists = json(&client.get("/playlists"));
        assert_eq!(playlists["pagination"]["total"], 1);
        let id = playlists["data"][0]["id"].as_str().unwrap();
        let playlist = json(&client.get(&format!("/playlists/{id}")));
        assert_eq!(playlist["playlist"]["public"], false);
        let titles = playlist["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|track| track["title"].clone());
        assert_eq!(titles.collect::<Vec<_>>(), ["One", "Three", "Two"]);
    }

    #[test]
    fn test_library() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let file = json!({
            "tracks": [{ "artist": "alpha", "album": "First", "track": "Two", "uri": "spotify:track:x" }],
            "albums": [{ "artist": "Alpha", "album": "First (Deluxe)", "uri": "spotify:album:x" }],
            "artists": [{ "name": "Beta", "uri": "spotify:artist:x" }, { "name": "Gamma" }],
            "shows": [],
            "episodes": [],
        });
        assert_eq!(import(&client, &file), counts(0, 3, 0, 1));
        assert_eq!(import(&client, &file), counts(0, 0, 0, 0));
        for list in ["tracks", "albums", "artists"] {
            let res = json(&client.get(&format!("/{list}?liked=true")));
            assert_eq!(res["pagination"]["total"], 1);
        }
        // Only for this user
        let other = Client::new(&library.ctx);
        assert_eq!(
            json(&other.get("/tracks?liked=true"))["pagination"]["total"],
            0
        );
    }

    #[test]
    fn test_streaming_history() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let stream = |ts: &str, ms_played: i64, title: &str| {
            json!({ "ts": ts, "ms_played": ms_played, "master_metadata_track_name": title,
                "master_metadata_album_artist_name": "Alpha", "master_metadata_album_album_name": "First",
                "spotify_track_uri": null, "episode_name": null })
        };
        let file = json!([
            stream("2025-03-01T10:00:41Z", 200_000, "One"),
            stream("2025-03-01T10:01:00Z", 2_000, "Two"),
            stream("2025-03-01T10:05:00Z", 200_000, "Unknown"),
            { "ts": "2025-03-01T11:00:00Z", "ms_played": 900_000, "master_metadata_track_name": null,
                "episode_name": "A podcast" },
        ]);
        assert_eq!(import(&client, &file), counts(0, 0, 1, 1));
        assert_eq!(import(&client, &file), counts(0, 0, 0, 0));

        // The same play in the history of the account data is not added again
        let file = json!([
            { "endTime": "2025-03-01 10:00", "artistName": "Alpha", "trackName": "One", "msPlayed": 200_000 },
            { "endTime": "2025-03-02 08:30", "artistName": "Alpha", "trackName": "One", "msPlayed": 200_000 },
        ]);
        assert_eq!(import(&client, &file), counts(0, 0, 1, 0));
        let plays = json(&client.get(&format!("/users/{}/plays", client.user.id)));
        assert_eq!(plays["pagination"]["total"], 2);
        // Without catalogs the unknown track waits
        let status = json(&client.get(&format!("/users/{}/spotify-import", client.user.id)));
        assert_eq!(status["queued"], 1);
        assert_eq!(plays["data"][0]["playedAt"], "2025-03-02T08:30:00Z");
    }

    #[test]
    fn test_is_export_file() {
        for name in [
            "Playlist1.json",
            "YourLibrary.json",
            "StreamingHistory_music_0.json",
            "Streaming_History_Audio_2020-2021_3.json",
        ] {
            assert!(super::is_export_file(name), "{name}");
        }
        for name in [
            "Playlist.json",
            "Userdata.json",
            "StreamingHistory_podcast_0.json",
            "YourLibrary.zip",
        ] {
            assert!(!super::is_export_file(name), "{name}");
        }
    }

    #[test]
    fn test_spotify_id() {
        let id = |uri| super::spotify_id(Some(uri));
        assert_eq!(
            id("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(),
            Some("4uLU6hMCjMI75M1A2tKUQC")
        );
        for uri in [
            "spotify:local:a:b:c:1",
            "spotify:track:",
            "spotify:track:../me",
            "spotify:track:a?b",
        ] {
            assert_eq!(id(uri), None, "{uri}");
        }
    }

    #[test]
    fn test_other_files_are_refused() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let path = format!("/users/{}/spotify-import", client.user.id);
        for file in [json!({ "userName": "x" }), json!([{ "searchQuery": "x" }])] {
            assert_eq!(client.post(&path, &file).status, Status::BadRequest);
        }
    }
}

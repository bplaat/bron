/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;

use anyhow::Result;
use bassiemusic_shared::api;
use bassiemusic_shared::database::{SyncedRow, all, change, find, find_by, save};
use bassiemusic_shared::library::{
    ALBUM_ARTISTS, Changes, Revisions, delete, links, put_track, remove_unused, set_links,
};
use bassiemusic_shared::models::{Album, Artist, ItemType, Track};
use bassiemusic_shared::scanner::{is_same_duration, refresh};
use bassiemusic_shared::text::{identity, search_text};
use bsql::Connection;
use small_http::Method;
use uuid::Uuid;

use crate::desktop::Desktop;
use crate::downloads::delete_file;
use crate::settings::{self, LIBRARY_CURSOR, LIBRARY_DATABASE_ID};

/// Rows that are deleted in one transaction, so that requests that write never wait long
const BATCH_SIZE: usize = 200;

impl Desktop {
    /// Get the changes of the library of the server, returns whether that was all of it
    pub(super) fn sync_library(&self) -> Result<bool> {
        let db = &self.library.database;
        let start = settings::get::<i64>(db, LIBRARY_CURSOR)?.unwrap_or(0);
        let mut database_id = settings::get::<String>(db, LIBRARY_DATABASE_ID)?;
        let mut cursor = start;
        let mut is_everything = start == 0;
        let mut track_ids = HashSet::new();
        let mut changes = Changes::default();
        let mut update = Update::default();
        // The first page also tells whether the server is there, which must not wait for a scan
        let mut page = self.library_page(cursor, database_id.as_deref())?;
        // A scan would delete albums of which the tracks are in a later page
        let paused = self.library.scanner.pause();
        loop {
            // The server was restored from a backup and sends everything again
            is_everything |= page.cursor < cursor
                || database_id
                    .as_ref()
                    .is_some_and(|id| *id != page.database_id);
            database_id = Some(page.database_id.clone());
            cursor = page.cursor;
            let has_more = page.has_more;
            track_ids.extend(page.tracks.iter().map(|track| track.id));
            change(db, |db, revisions| {
                update.apply(db, revisions, &mut changes, page)
            })?;
            // A sync that stops at a later page doesn't know them anymore
            for file in update.old_downloads.drain(..) {
                if let Err(error) = delete_file(&self.library.music_path(), &file) {
                    log::warn!("Can't delete the old version of {:?}: {error}", file.path);
                }
            }
            if !has_more {
                break;
            }
            page = self.library_page(cursor, database_id.as_deref())?;
        }
        if is_everything {
            // Then it does not tell what is deleted
            let mut deleted = all::<Uuid>(db, "SELECT id FROM tracks WHERE remote = 1", ())?;
            deleted.retain(|id| !track_ids.contains(id));
            delete_tracks(db, &mut changes, &deleted)?;
        }
        if !changes.albums.is_empty() || is_everything {
            refresh(db, &mut changes)?;
        }
        // When it stops before this, the next sync gets the same changes again
        settings::set(db, LIBRARY_CURSOR, Some(cursor))?;
        settings::set(db, LIBRARY_DATABASE_ID, database_id)?;
        drop(paused);
        if update.has_new_files {
            self.scan();
        }
        Ok(is_everything)
    }

    fn library_page(
        &self,
        cursor: i64,
        database_id: Option<&str>,
    ) -> Result<api::LibrarySyncResponse> {
        let mut path = format!("/api/sync/library?cursor={cursor}");
        if let Some(database_id) = database_id {
            path.push_str(&format!("&databaseId={database_id}"));
        }
        self.server.fetch_json(Method::Get, &path, None::<&()>)
    }

    /// Delete the tracks that are only on the server and the playlists that only had those
    pub(super) fn delete_server_music(&self) -> Result<()> {
        let db = &self.library.database;
        let _paused = self.library.scanner.pause();
        let playlists = all::<Uuid>(
            db,
            "SELECT DISTINCT pt.playlist_id FROM playlist_tracks pt JOIN tracks t ON t.id = pt.track_id
                WHERE t.remote = 1 AND t.path IS NULL",
            (),
        )?;
        let ids = all::<Uuid>(db, "SELECT id FROM tracks WHERE remote = 1", ())?;
        let mut changes = Changes::default();
        delete_tracks(db, &mut changes, &ids)?;
        change(db, |db, revisions| {
            remove_unused(db, revisions, &mut changes)?;
            for id in playlists {
                let is_empty = !db.query_some::<bool>(
                    "SELECT EXISTS (SELECT 1 FROM playlist_tracks WHERE playlist_id = ?)",
                    id,
                )?;
                if is_empty {
                    delete(
                        db,
                        revisions,
                        ItemType::Playlist,
                        id,
                        Some(self.library.user.id),
                    )?;
                }
            }
            db.execute("DELETE FROM pins", ())?;
            // Nothing was deleted by the user, so after a new login everything has to come back
            db.execute("DELETE FROM deletions", ())?;
            Ok(())
        })
    }
}

// MARK: Update
/// Puts the pages of the server in the database
#[derive(Default)]
struct Update {
    /// Downloaded files of which the server has another version
    old_downloads: Vec<Track>,
    /// Whether files of the user are not the same as a track of the server anymore, the scan gives
    /// them their own track
    has_new_files: bool,
}

impl Update {
    fn apply(
        &mut self,
        db: &Connection,
        revisions: &mut Revisions,
        changes: &mut Changes,
        page: api::LibrarySyncResponse,
    ) -> Result<()> {
        // Albums and artists without tracks are deleted when everything is there
        for deletion in page.deletions {
            if deletion.item_type == api::ItemType::Track {
                delete_track(db, revisions, changes, deletion.id)?;
            }
        }
        for artist in page.artists {
            put_artist(db, revisions, changes, artist)?;
        }
        for album in page.albums {
            put_album(db, revisions, changes, album)?;
        }
        for track in page.tracks {
            self.put_track(db, revisions, changes, track)?;
        }
        Ok(())
    }

    fn put_track(
        &mut self,
        db: &Connection,
        revisions: &mut Revisions,
        changes: &mut Changes,
        track: api::SyncTrack,
    ) -> Result<()> {
        let id = track.id;
        let mut old = find::<Track>(db, id)?;
        if old.is_none()
            && let Some(local_id) = find_local_track(db, &track)?
        {
            take_over(db, revisions, ItemType::Track, local_id, id)?;
            old = find(db, id)?;
        }
        let old = old.unwrap_or_else(|| Track {
            id,
            created_at: track.created_at,
            ..Default::default()
        });
        let file_name = track.file_name.clone();
        let size = track.size;

        if old.path.is_some() && old.missing_at.is_none() {
            let is_same = old.identity == track.identity
                && is_same_duration(old.duration_ms, track.duration_ms);
            if is_same && !(old.downloaded && old.size != track.size) {
                // The file on this computer is played, so its own details are shown
                changes.albums.insert(track.album_id);
                let row = Track {
                    album_id: track.album_id,
                    remote: true,
                    catalog: track.catalog,
                    ..old
                };
                save(db, revisions, row, false)?;
                return save_remote_file(db, id, file_name, size);
            }
            if old.downloaded {
                self.old_downloads.push(old.clone());
            } else {
                self.has_new_files = true;
            }
        }

        let album = find::<Album>(db, track.album_id)?.unwrap_or_default();
        let genres = track.metadata.genres.clone();
        let row = Track {
            album_id: track.album_id,
            identity: track.identity,
            search: search_text(&format!("{} {} {}", track.title, track.artist, album.title)),
            title: track.title,
            sort_title: track.sort_title,
            artist: track.artist,
            disc: track.disc,
            disc_total: track.metadata.disc_total,
            track: track.track,
            track_total: track.metadata.track_total,
            duration_ms: track.duration_ms,
            codec: track.codec.into(),
            bitrate: track.bitrate,
            sample_rate: track.sample_rate,
            channels: track.channels,
            explicit: track.explicit,
            cover_id: track.cover_id,
            path: None,
            size: track.size,
            modified_at: 0,
            // Catalog tracks are shown, but can't be played
            missing_at: if track.available || track.catalog {
                None
            } else {
                old.missing_at.or(Some(revisions.now))
            },
            remote: true,
            catalog: track.catalog,
            downloaded: false,
            metadata: serde_json::to_string(&track.metadata)?,
            ..old
        };
        put_track(db, revisions, changes, row, &track.artist_ids, &genres)?;
        save_remote_file(db, id, file_name, size)
    }
}

fn save_remote_file(db: &Connection, id: Uuid, file_name: String, size: i64) -> Result<()> {
    db.execute(
        "INSERT INTO remote_files (track_id, file_name, size) VALUES (?, ?, ?)
            ON CONFLICT DO UPDATE SET file_name = excluded.file_name, size = excluded.size",
        (id, file_name, size),
    )?;
    Ok(())
}

// MARK: Artists and albums
fn put_artist(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    artist: api::SyncArtist,
) -> Result<()> {
    let identity = identity(&[&artist.name]);
    let old = find_or_take_over::<Artist>(db, revisions, ItemType::Artist, artist.id, &identity)?;
    // The albums are sorted on the name of their first artist
    if old
        .as_ref()
        .is_some_and(|old| old.sort_name != artist.sort_name)
    {
        changes.albums.extend(all::<Uuid>(
            db,
            "SELECT album_id FROM album_artists WHERE artist_id = ?",
            artist.id,
        )?);
    }
    let row = Artist {
        id: artist.id,
        identity,
        search: search_text(&artist.name),
        name: artist.name,
        sort_name: artist.sort_name,
        cover_id: artist.cover_id,
        ..old.unwrap_or_else(|| Artist {
            created_at: artist.created_at,
            ..Default::default()
        })
    };
    save(db, revisions, row, false)
}

fn put_album(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    album: api::SyncAlbum,
) -> Result<()> {
    let id = album.id;
    let old = find_or_take_over::<Album>(db, revisions, ItemType::Album, id, &album.identity)?;
    let has_other_artists = links(db, ALBUM_ARTISTS, id)? != album.artist_ids;
    let row = Album {
        id,
        identity: album.identity,
        search: search_text(&format!("{} {}", album.title, album.artist)),
        title: album.title,
        sort_title: album.sort_title,
        artist: album.artist,
        kind: album.kind.into(),
        date: album.date,
        year: album.year,
        compilation: album.compilation,
        cover_id: album.cover_id,
        ..old.unwrap_or_else(|| Album {
            created_at: album.created_at,
            ..Default::default()
        })
    };
    save(db, revisions, row, has_other_artists)?;
    changes.albums.insert(id);
    set_links(db, ALBUM_ARTISTS, id, &album.artist_ids)
}

/// The row of an item of the server, a local one with the same identity gets the id of the server
fn find_or_take_over<T: SyncedRow>(
    db: &Connection,
    revisions: &mut Revisions,
    item_type: ItemType,
    id: Uuid,
    identity: &str,
) -> Result<Option<T>> {
    if let Some(row) = find(db, id)? {
        return Ok(Some(row));
    }
    let Some(local) = find_by::<T>(db, "identity", identity.to_string())? else {
        return Ok(None);
    };
    take_over(db, revisions, item_type, local.id(), id)?;
    find(db, id)
}

// MARK: Local tracks
/// A local track that is the same as one of the server, preferably with the same file
fn find_local_track(db: &Connection, track: &api::SyncTrack) -> Result<Option<Uuid>> {
    Ok(db.query_first(
        "SELECT id FROM tracks WHERE identity = ?1 AND remote = 0 AND duration_ms BETWEEN ?2 - 3000 AND ?2 + 3000
            ORDER BY missing_at IS NOT NULL, size != ?3, path LIMIT 1",
        (track.identity.clone(), track.duration_ms, track.size),
    )?)
}

/// Give a local item the id of the server. Its user data gets a new revision, because it can be
/// sent to the server from now on.
fn take_over(
    db: &Connection,
    revisions: &mut Revisions,
    item_type: ItemType,
    from: Uuid,
    to: Uuid,
) -> Result<()> {
    let table = match item_type {
        ItemType::Artist => "artists",
        ItemType::Album => "albums",
        _ => "tracks",
    };
    let revision = revisions.next();
    // The foreign keys change with it
    db.execute(
        format!("UPDATE {table} SET id = ?, revision = ? WHERE id = ?"),
        (to, revision, from),
    )?;
    db.execute(
        "UPDATE OR REPLACE likes SET item_id = ?, revision = ? WHERE item_type = ? AND item_id = ?",
        (to, revision, item_type, from),
    )?;
    db.execute(
        "UPDATE OR REPLACE pins SET item_id = ? WHERE item_type = ? AND item_id = ?",
        (to, item_type, from),
    )?;
    if item_type == ItemType::Track {
        db.execute(
            "UPDATE plays SET revision = ? WHERE track_id = ?",
            (revision, to),
        )?;
        db.execute(
            "UPDATE playlists SET revision = ?
                WHERE id IN (SELECT playlist_id FROM playlist_tracks WHERE track_id = ?)",
            (revision, to),
        )?;
    }
    Ok(())
}

// MARK: Deleting
fn delete_tracks(db: &Connection, changes: &mut Changes, ids: &[Uuid]) -> Result<()> {
    for ids in ids.chunks(BATCH_SIZE) {
        change(db, |db, revisions| {
            for id in ids {
                delete_track(db, revisions, changes, *id)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Delete a track that is not on the server anymore. One with a file on this computer becomes a
/// local track, and a downloaded file becomes one of the user.
fn delete_track(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    id: Uuid,
) -> Result<()> {
    let Some(track) = find::<Track>(db, id)?.filter(|track| track.remote) else {
        return Ok(());
    };
    if track.path.is_none() {
        changes.albums.insert(track.album_id);
        return delete(db, revisions, ItemType::Track, id, None);
    }
    db.execute("DELETE FROM remote_files WHERE track_id = ?", id)?;
    let row = Track {
        remote: false,
        downloaded: false,
        catalog: false,
        ..track
    };
    save(db, revisions, row, false)
}

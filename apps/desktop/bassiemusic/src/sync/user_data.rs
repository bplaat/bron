/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use bassiemusic_shared::api;
use bassiemusic_shared::database::{all, change, id_literals};
use bassiemusic_shared::library::Revisions;
use bassiemusic_shared::models::ItemType;
use bassiemusic_shared::user_data::{UserChanges, changes_since, merge_changes};
use bsql::Connection;
use small_http::Method;
use uuid::Uuid;

use crate::desktop::Desktop;
use crate::settings::{self, LIBRARY_CURSOR, PUSHED_REVISION, USER_CURSOR, USER_DATABASE_ID};

/// The most changes that the server sends in one answer
const PAGE_LIMIT: i64 = 1000;

impl Desktop {
    /// Sync the likes, plays and playlists both ways. `has_everything` tells whether the whole
    /// library was just synced.
    pub(super) fn sync_user_data(&self, server_user_id: Uuid, has_everything: bool) -> Result<()> {
        let db = &self.library.database;
        let user_id = self.library.user.id;
        let path = format!("/api/users/{server_user_id}/sync");
        loop {
            // After a login first only get the data, so that an old playlist is not sent back
            let cursor = settings::get::<i64>(db, USER_CURSOR)?;
            let database_id = settings::get::<String>(db, USER_DATABASE_ID)?;
            let pushed = settings::get::<i64>(db, PUSHED_REVISION)?.unwrap_or(0);
            let (revision, sent) = match cursor {
                None => (0, UserChanges::default()),
                Some(_) => change(db, |db, revisions| {
                    let mut changes = changes_since(db, user_id, pushed)?;
                    ServerItems::load(db)?.retain(&mut changes);
                    for playlist in &mut changes.playlists {
                        playlist.base_track_ids = remote_playlist(db, playlist.playlist.id)?;
                    }
                    Ok((revisions.current(), changes))
                })?,
            };
            let sent_playlists = sent
                .playlists
                .iter()
                .map(|change| (change.playlist.id, change.track_ids.clone()))
                .collect::<HashMap<_, _>>();
            let body = api::UserSync {
                database_id: database_id.clone(),
                limit: Some(PAGE_LIMIT),
                ..sent.into_api(cursor.unwrap_or(0))
            };
            let res = self
                .server
                .fetch_json::<api::UserSync>(Method::Post, &path, Some(&body))?;
            let new_cursor = res.cursor;
            let has_more = res.has_more == Some(true);
            let is_same_database = database_id.is_none() || res.database_id == database_id;
            let new_database_id = res.database_id.clone();
            let changes = UserChanges::from_api(user_id, res);

            // Music that was added after the library was synced comes with the next sync
            if !has_everything && has_unknown_items(db, &changes)? {
                return settings::set(db, LIBRARY_CURSOR, None::<i64>);
            }
            // Otherwise the server was restored from a backup and misses the changes since then
            let is_newer = is_same_database && cursor.is_some_and(|cursor| new_cursor >= cursor);
            change(db, |db, revisions| {
                // The user can change something while the server answers
                let is_unchanged = changes_since(db, user_id, revision)? == UserChanges::default();
                merge(db, revisions, user_id, changes, sent_playlists, is_newer)?;
                settings::set(db, USER_CURSOR, Some(new_cursor))?;
                settings::set(db, USER_DATABASE_ID, new_database_id)?;
                if is_newer && is_unchanged {
                    // What was merged is already on the server
                    settings::set(db, PUSHED_REVISION, Some(revisions.current()))?;
                } else if !is_newer {
                    settings::set(db, PUSHED_REVISION, None::<i64>)?;
                }
                Ok(())
            })?;
            if is_newer && !has_more {
                return Ok(());
            }
        }
    }
}

/// Merge the answer of the server, `sent` has the tracks of the playlists that were sent to it
fn merge(
    db: &Connection,
    revisions: &mut Revisions,
    user_id: Uuid,
    mut changes: UserChanges,
    mut sent: HashMap<Uuid, Vec<Uuid>>,
    is_newer: bool,
) -> Result<()> {
    let server = ServerItems::load(db)?;
    let mut remote_playlists = Vec::new();
    for change in &mut changes.playlists {
        let id = change.playlist.id;
        if is_newer {
            change.base_track_ids = match sent.remove(&id) {
                Some(track_ids) => track_ids,
                None => remote_playlist(db, id)?,
            };
            // A track that is gone from the server can still be on this computer
            change
                .base_track_ids
                .retain(|id| server.tracks.contains(id));
        }
        remote_playlists.push((id, change.track_ids.clone()));
    }
    merge_changes(db, revisions, user_id, changes)?;
    // The server only answers with the playlists that are not the same as what was sent
    for (id, track_ids) in remote_playlists.into_iter().chain(sent) {
        db.execute(
            "INSERT OR REPLACE INTO remote_playlists (playlist_id, track_ids)
                SELECT id, ? FROM playlists WHERE id = ?",
            (serde_json::to_string(&track_ids)?, id),
        )?;
    }
    Ok(())
}

/// The tracks of a playlist as the server last sent them
fn remote_playlist(db: &Connection, id: Uuid) -> Result<Vec<Uuid>> {
    let track_ids = db.query_first::<String>(
        "SELECT track_ids FROM remote_playlists WHERE playlist_id = ?",
        id,
    )?;
    Ok(track_ids.map_or(Ok(Vec::new()), |json| serde_json::from_str(&json))?)
}

// MARK: ServerItems
/// The items that the server knows, everything else never leaves this computer
#[derive(Default)]
struct ServerItems {
    tracks: HashSet<Uuid>,
    albums: HashSet<Uuid>,
    artists: HashSet<Uuid>,
}

impl ServerItems {
    fn load(db: &Connection) -> Result<Self> {
        let ids =
            |query: &str| Ok::<_, anyhow::Error>(all::<Uuid>(db, query, ())?.into_iter().collect());
        Ok(Self {
            tracks: ids("SELECT id FROM tracks WHERE remote = 1")?,
            albums: ids("SELECT DISTINCT album_id FROM tracks WHERE remote = 1")?,
            artists: ids(
                "SELECT l.artist_id FROM track_artists l JOIN tracks t ON t.id = l.track_id WHERE t.remote = 1
                    UNION SELECT l.artist_id FROM album_artists l JOIN tracks t ON t.album_id = l.album_id
                        WHERE t.remote = 1",
            )?,
        })
    }

    fn retain(&self, changes: &mut UserChanges) {
        changes.likes.retain(|like| match like.item_type {
            ItemType::Artist => self.artists.contains(&like.item_id),
            ItemType::Album => self.albums.contains(&like.item_id),
            ItemType::Track => self.tracks.contains(&like.item_id),
            ItemType::Playlist | ItemType::Library => true,
        });
        changes
            .plays
            .retain(|play| self.tracks.contains(&play.track_id));
        for change in &mut changes.playlists {
            change.track_ids.retain(|id| self.tracks.contains(id));
        }
    }
}

/// Whether there is something about music that is not in the database yet. Playlists of other users
/// are never synced.
fn has_unknown_items(db: &Connection, changes: &UserChanges) -> Result<bool> {
    let liked = |item_type| {
        changes
            .likes
            .iter()
            .filter(move |like| like.item_type == item_type)
            .map(|like| like.item_id)
    };
    let tracks = liked(ItemType::Track)
        .chain(changes.plays.iter().map(|play| play.track_id))
        .chain(
            changes
                .playlists
                .iter()
                .flat_map(|change| &change.track_ids)
                .copied(),
        )
        .collect::<HashSet<_>>();
    for (table, ids) in [
        ("tracks", tracks),
        ("albums", liked(ItemType::Album).collect()),
        ("artists", liked(ItemType::Artist).collect()),
    ] {
        let count = db.query_some::<i64>(
            format!(
                "SELECT COUNT(*) FROM {table} WHERE id IN ({})",
                id_literals(ids.iter().copied())
            ),
            (),
        )?;
        if count != ids.len() as i64 {
            return Ok(true);
        }
    }
    Ok(false)
}

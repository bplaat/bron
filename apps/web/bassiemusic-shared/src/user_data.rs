/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The likes, plays and playlists of users, and how changes of other clients are merged.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;
use crate::database::{Revisions, all, id_literal, id_literals};
use crate::library::delete;
use crate::models::{ItemType, Playlist};

/// The most tracks in a playlist or queue
pub const MAX_TRACKS: usize = 10_000;

// MARK: UserChanges
/// A like or unlike
#[derive(Clone, Debug, PartialEq)]
pub struct Like {
    /// Type of the item
    pub item_type: ItemType,
    /// Id of the item
    pub item_id: Uuid,
    /// Whether it is liked
    pub liked: bool,
    /// When the user changed it
    pub updated_at: Timestamp,
}

/// A track that was played
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    /// Random id of the client
    pub id: Uuid,
    /// Id of the track
    pub track_id: Uuid,
    /// When it was played
    pub played_at: Timestamp,
}

/// A new or changed playlist
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistChange {
    /// The playlist
    pub playlist: Playlist,
    /// Its tracks
    pub track_ids: Vec<Uuid>,
    /// The tracks that the sender last got, empty when it never got them
    pub base_track_ids: Vec<Uuid>,
}

/// Changes of the data of a user, sent by a client or for a client
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserChanges {
    /// Changed likes
    pub likes: Vec<Like>,
    /// New and changed playlists
    pub playlists: Vec<PlaylistChange>,
    /// New plays
    pub plays: Vec<Play>,
    /// Deleted playlists
    pub deleted_playlist_ids: Vec<Uuid>,
}

/// Merge changes into the data of a user. The newest change of a like wins and playlists are
/// merged. What is not valid or not known is skipped so that it never blocks the other changes.
pub fn merge_changes(
    db: &Connection,
    revisions: &mut Revisions,
    user_id: Uuid,
    changes: UserChanges,
) -> Result<()> {
    for like in changes.likes {
        save_like(db, revisions, user_id, like)?;
    }
    for change in changes.playlists {
        merge_playlist(db, revisions, user_id, change)?;
    }
    for id in changes.deleted_playlist_ids {
        if find_playlist(db, id)?.is_some_and(|playlist| playlist.user_id == user_id) {
            delete(db, revisions, ItemType::Playlist, id, Some(user_id))?;
        }
    }
    save_plays(db, revisions, user_id, changes.plays)
}

/// The changes of the data of a user after a revision
pub fn changes_since(db: &Connection, user_id: Uuid, revision: i64) -> Result<UserChanges> {
    changes_between(db, user_id, revision, i64::MAX)
}

/// The end of a page with at most `limit` changes of a user after a revision, and whether more
/// come after it
pub fn page_end(
    db: &Connection,
    user_id: Uuid,
    after: i64,
    limit: i64,
    current: i64,
) -> Result<(i64, bool)> {
    let mut revisions = all::<i64>(
        db,
        "SELECT revision FROM (
            SELECT * FROM (SELECT revision FROM likes WHERE user_id = ?1 AND revision > ?2 ORDER BY revision LIMIT ?3 + 1)
            UNION ALL SELECT * FROM (SELECT revision FROM plays WHERE user_id = ?1 AND revision > ?2 ORDER BY revision LIMIT ?3 + 1)
            UNION ALL SELECT * FROM (SELECT revision FROM playlists WHERE user_id = ?1 AND revision > ?2
                ORDER BY revision LIMIT ?3 + 1)
            UNION ALL SELECT * FROM (SELECT revision FROM deletions WHERE user_id = ?1 AND revision > ?2
                ORDER BY revision LIMIT ?3 + 1))
        ORDER BY revision LIMIT ?3 + 1",
        (user_id, after, limit),
    )?;
    let has_more = revisions.len() as i64 > limit;
    if has_more {
        revisions.pop();
    }
    Ok(match revisions.last() {
        Some(last) if has_more => (*last, true),
        _ => (current, false),
    })
}

/// The changes of the data of a user after a revision up to and with another one
pub fn changes_between(
    db: &Connection,
    user_id: Uuid,
    revision: i64,
    until: i64,
) -> Result<UserChanges> {
    let likes = all::<(ItemType, Uuid, bool, Timestamp)>(
        db,
        "SELECT item_type, item_id, liked, updated_at FROM likes WHERE user_id = ? AND revision > ? AND revision <= ?
            ORDER BY revision",
        (user_id, revision, until),
    )?
    .into_iter()
    .map(|(item_type, item_id, liked, updated_at)| Like {
        item_type,
        item_id,
        liked,
        updated_at,
    })
    .collect();
    let plays = all::<(Uuid, Uuid, Timestamp)>(
        db,
        "SELECT id, track_id, played_at FROM plays WHERE user_id = ? AND revision > ? AND revision <= ? ORDER BY revision",
        (user_id, revision, until),
    )?
    .into_iter()
    .map(|(id, track_id, played_at)| Play {
        id,
        track_id,
        played_at,
    })
    .collect();
    let playlists = all::<Playlist>(
        db,
        format!(
            "SELECT {} FROM playlists WHERE user_id = ? AND revision > ? AND revision <= ? ORDER BY revision",
            Playlist::columns()
        ),
        (user_id, revision, until),
    )?;
    let mut track_ids = HashMap::<Uuid, Vec<Uuid>>::new();
    for (playlist_id, track_id) in all::<(Uuid, Uuid)>(
        db,
        format!(
            "SELECT playlist_id, track_id FROM playlist_tracks WHERE playlist_id IN ({}) ORDER BY playlist_id, position",
            id_literals(playlists.iter().map(|playlist| playlist.id))
        ),
        (),
    )? {
        track_ids.entry(playlist_id).or_default().push(track_id);
    }
    Ok(UserChanges {
        likes,
        playlists: playlists
            .into_iter()
            .map(|playlist| {
                let track_ids = track_ids.remove(&playlist.id).unwrap_or_default();
                PlaylistChange {
                    playlist,
                    track_ids,
                    base_track_ids: Vec::new(),
                }
            })
            .collect(),
        plays,
        // A new client has nothing to delete
        deleted_playlist_ids: if revision == 0 {
            Vec::new()
        } else {
            all(
                db,
                "SELECT id FROM deletions WHERE user_id = ? AND revision > ? AND revision <= ? ORDER BY revision",
                (user_id, revision, until),
            )?
        },
    })
}

/// The time of a change of a client in seconds, a clock that is ahead can not win forever
fn change_time(time: Timestamp, now: Timestamp) -> Timestamp {
    Timestamp::from_second(time.as_second()).map_or(now, |time| time.min(now))
}

// MARK: Likes
/// Like or unlike an item, unless there is a newer change
pub fn save_like(
    db: &Connection,
    revisions: &mut Revisions,
    user_id: Uuid,
    like: Like,
) -> Result<()> {
    if !item_exists(db, like.item_type, like.item_id, user_id)? {
        return Ok(());
    }
    let updated_at = change_time(like.updated_at, revisions.now);
    let old = db.query_first::<(bool, Timestamp)>(
        "SELECT liked, updated_at FROM likes WHERE user_id = ? AND item_type = ? AND item_id = ?",
        (user_id, like.item_type, like.item_id),
    )?;
    let is_change = match old {
        Some(old) => old.1 <= updated_at && old != (like.liked, updated_at),
        None => like.liked,
    };
    if is_change {
        db.execute(
            "INSERT INTO likes (user_id, item_type, item_id, liked, revision, updated_at) VALUES (?, ?, ?, ?, ?, ?)
                ON CONFLICT DO UPDATE SET liked = excluded.liked, revision = excluded.revision,
                    updated_at = excluded.updated_at",
            (
                user_id,
                like.item_type,
                like.item_id,
                like.liked,
                revisions.next(),
                updated_at,
            ),
        )?;
    }
    Ok(())
}

/// Whether an item exists that the user can like
pub(crate) fn item_exists(
    db: &Connection,
    item_type: ItemType,
    id: Uuid,
    user_id: Uuid,
) -> Result<bool> {
    let Some(table) = item_type.table() else {
        return Ok(false);
    };
    let access = if item_type == ItemType::Playlist {
        format!(" AND (public = 1 OR user_id = {})", id_literal(user_id))
    } else {
        String::new()
    };
    Ok(db.query_some(
        format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?{access})"),
        id,
    )?)
}

// MARK: Plays
/// Add plays, the ones with a known id are ignored
pub fn save_plays(
    db: &Connection,
    revisions: &mut Revisions,
    user_id: Uuid,
    plays: Vec<Play>,
) -> Result<()> {
    for play in plays {
        db.execute(
            "INSERT INTO plays (id, user_id, track_id, played_at, revision)
                SELECT ?, ?, id, ?, ? FROM tracks WHERE id = ? ON CONFLICT DO NOTHING",
            (
                play.id,
                user_id,
                change_time(play.played_at, revisions.now),
                revisions.next(),
                play.track_id,
            ),
        )?;
    }
    Ok(())
}

// MARK: Playlists
/// Find a playlist by its id
pub fn find_playlist(db: &Connection, id: Uuid) -> Result<Option<Playlist>> {
    Ok(db.query_first(
        format!("SELECT {} FROM playlists WHERE id = ?", Playlist::columns()),
        id,
    )?)
}

/// The ids of the tracks in a playlist
pub fn playlist_track_ids(db: &Connection, id: Uuid) -> Result<Vec<Uuid>> {
    all(
        db,
        "SELECT track_id FROM playlist_tracks WHERE playlist_id = ? ORDER BY position",
        id,
    )
}

pub(crate) fn is_valid_playlist_name(name: &str) -> bool {
    (1..=128).contains(&name.trim().chars().count())
}

/// Insert or update a playlist, and replace its tracks when they are given
pub fn save_playlist(
    db: &Connection,
    revisions: &mut Revisions,
    playlist: Playlist,
    track_ids: Option<&[Uuid]>,
) -> Result<()> {
    let id = playlist.id;
    db.execute(
        format!(
            "INSERT INTO playlists ({}) VALUES ({}) ON CONFLICT (id) DO UPDATE SET name = excluded.name,
                public = excluded.public, revision = excluded.revision, updated_at = excluded.updated_at",
            Playlist::columns(),
            Playlist::values()
        ),
        Playlist {
            revision: revisions.next(),
            ..playlist
        },
    )?;
    let Some(track_ids) = track_ids else {
        return Ok(());
    };
    db.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?", id)?;
    for (position, track_id) in (0_i64..).zip(track_ids) {
        db.execute(
            "INSERT INTO playlist_tracks (playlist_id, position, track_id) VALUES (?, ?, ?)",
            (id, position, *track_id),
        )?;
    }
    Ok(())
}

/// Merge a playlist of another device. The newest name and visibility win, and of the tracks the
/// changes of both devices are kept.
fn merge_playlist(
    db: &Connection,
    revisions: &mut Revisions,
    user_id: Uuid,
    change: PlaylistChange,
) -> Result<()> {
    let PlaylistChange {
        playlist,
        track_ids,
        base_track_ids,
    } = change;
    let old = find_playlist(db, playlist.id)?;
    let is_refused = match &old {
        Some(old) => old.user_id != user_id,
        // A deletion always wins
        None => db.query_some::<bool>(
            "SELECT EXISTS (SELECT 1 FROM deletions WHERE id = ?)",
            playlist.id,
        )?,
    };
    if is_refused || !is_valid_playlist_name(&playlist.name) || track_ids.len() > MAX_TRACKS {
        return Ok(());
    }
    let sent_ids = track_ids.clone();
    let known = all::<Uuid>(
        db,
        format!(
            "SELECT id FROM tracks WHERE id IN ({})",
            id_literals(track_ids.iter().copied())
        ),
        (),
    )?
    .into_iter()
    .collect::<HashSet<_>>();
    let mut track_ids = track_ids
        .into_iter()
        .filter(|id| known.contains(id))
        .collect::<Vec<_>>();
    let mut playlist = Playlist {
        user_id,
        name: playlist.name.trim().to_string(),
        created_at: change_time(playlist.created_at, revisions.now),
        updated_at: change_time(playlist.updated_at, revisions.now),
        ..playlist
    };
    if let Some(old) = old {
        let old_ids = playlist_track_ids(db, old.id)?;
        if sent_ids == old_ids
            && (&playlist.name, playlist.public, playlist.updated_at)
                == (&old.name, old.public, old.updated_at)
        {
            return Ok(());
        }
        track_ids = if old.updated_at > playlist.updated_at {
            playlist = old;
            merge_track_ids(&base_track_ids, &old_ids, &track_ids)
        } else {
            merge_track_ids(&base_track_ids, &track_ids, &old_ids)
        };
        track_ids.truncate(MAX_TRACKS);
    }
    // Always a new revision when it is not what the sender has, as it needs what came out of it
    save_playlist(db, revisions, playlist, Some(&track_ids))
}

/// Merge two changed versions of a list of tracks: what one of them removed since the base is gone
/// and what one of them added is there, in the order of the newest version
pub fn merge_track_ids(base: &[Uuid], newest: &[Uuid], other: &[Uuid]) -> Vec<Uuid> {
    /// A track can be in a list more than once, so also count which one it is
    fn places(ids: &[Uuid]) -> Vec<(Uuid, usize)> {
        let mut counts = HashMap::new();
        ids.iter()
            .map(|id| {
                let count = counts.entry(*id).or_insert(0);
                *count += 1;
                (*id, *count)
            })
            .collect()
    }
    let base = places(base).into_iter().collect::<HashSet<_>>();
    let (newest, other) = (places(newest), places(other));
    let in_newest = newest.iter().copied().collect::<HashSet<_>>();
    let in_other = other.iter().copied().collect::<HashSet<_>>();

    // The tracks that were added after each track of the newest version, or at the start
    let mut added = HashMap::<Option<(Uuid, usize)>, Vec<Uuid>>::new();
    let mut previous = None;
    for place in other {
        if in_newest.contains(&place) {
            previous = Some(place);
        } else if !base.contains(&place) {
            added.entry(previous).or_default().push(place.0);
        }
    }
    let mut merged = added.remove(&None).unwrap_or_default();
    for place in newest {
        if in_other.contains(&place) || !base.contains(&place) {
            merged.push(place.0);
        }
        merged.extend(added.remove(&Some(place)).unwrap_or_default());
    }
    merged
}

// MARK: API
impl UserChanges {
    /// Read the changes that were sent for a user
    pub fn from_api(user_id: Uuid, body: api::UserSync) -> Self {
        Self {
            likes: body
                .likes
                .into_iter()
                .map(|like| Like {
                    item_type: like.item_type.into(),
                    item_id: like.item_id,
                    liked: like.liked,
                    updated_at: like.updated_at,
                })
                .collect(),
            playlists: body
                .playlists
                .into_iter()
                .map(|playlist| PlaylistChange {
                    playlist: Playlist {
                        id: playlist.id,
                        user_id,
                        name: playlist.name,
                        public: playlist.public,
                        revision: 0,
                        created_at: playlist.created_at,
                        updated_at: playlist.updated_at,
                    },
                    track_ids: playlist.track_ids,
                    base_track_ids: playlist.base_track_ids.unwrap_or_default(),
                })
                .collect(),
            plays: body.plays.into_iter().map(Into::into).collect(),
            deleted_playlist_ids: body.deleted_playlist_ids,
        }
    }

    /// The changes as they are sent, with the revision up to which they go
    pub fn into_api(self, cursor: i64) -> api::UserSync {
        api::UserSync {
            cursor,
            database_id: None,
            limit: None,
            has_more: None,
            likes: self
                .likes
                .into_iter()
                .map(|like| api::SyncLike {
                    item_type: like.item_type.into(),
                    item_id: like.item_id,
                    liked: like.liked,
                    updated_at: like.updated_at,
                })
                .collect(),
            playlists: self
                .playlists
                .into_iter()
                .map(|change| api::SyncPlaylist {
                    id: change.playlist.id,
                    name: change.playlist.name,
                    public: change.playlist.public,
                    track_ids: change.track_ids,
                    base_track_ids: Some(change.base_track_ids).filter(|ids| !ids.is_empty()),
                    created_at: change.playlist.created_at,
                    updated_at: change.playlist.updated_at,
                })
                .collect(),
            plays: self
                .plays
                .into_iter()
                .map(|play| api::PlayItem {
                    id: play.id,
                    track_id: play.track_id,
                    played_at: play.played_at,
                })
                .collect(),
            deleted_playlist_ids: self.deleted_playlist_ids,
        }
    }
}

impl From<api::PlayItem> for Play {
    fn from(play: api::PlayItem) -> Self {
        Self {
            id: play.id,
            track_id: play.track_id,
            played_at: play.played_at,
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        base: String,
        client: String,
        server: String,
        newest: String,
        merged: String,
    }

    #[test]
    fn test_shared_playlist_cases() {
        let ids = |text: &str| {
            text.bytes()
                .map(|byte| Uuid::from_bytes([byte; 16]))
                .collect::<Vec<_>>()
        };
        let cases = include_str!("../tests/playlists.json");
        for case in serde_json::from_str::<Vec<Case>>(cases).unwrap() {
            let (newest, other) = match case.newest.as_str() {
                "client" => (&case.client, &case.server),
                _ => (&case.server, &case.client),
            };
            assert_eq!(
                merge_track_ids(&ids(&case.base), &ids(newest), &ids(other)),
                ids(&case.merged),
                "{} {} {}",
                case.base,
                case.client,
                case.server
            );
        }
    }
}

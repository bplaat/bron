/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Changes of the artists, albums and tracks, used inside [`crate::database::change`].

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use bsql::Connection;
use uuid::Uuid;

pub use crate::database::Revisions;
use crate::database::{all, change, find, find_by, id_literal, save};
use crate::models::{Album, Artist, ItemType, Track};
use crate::text::{identity, search_text, sort_key};

// Rows that are changed in one transaction, so that requests that write never wait long
pub(crate) const BATCH_SIZE: usize = 200;

// MARK: Changes
/// What changed in the library during a scan
#[derive(Default)]
pub struct Changes {
    /// Albums to refresh after the scan
    pub albums: HashSet<Uuid>,
    // The first file that names an artist or album decides how it is written, so that different
    // spellings do not change it again and again
    named: HashSet<String>,
    // Where the tracks of an artist or album went, which gets its likes when nothing is left
    moved: HashMap<Uuid, Uuid>,
}

impl Changes {
    fn name(&mut self, item_type: ItemType, identity: &str) -> bool {
        self.named.insert(format!("{item_type:?}|{identity}"))
    }

    fn moved(&mut self, from: &[Uuid], to: &[Uuid]) {
        self.moved
            .extend(from.iter().zip(to).filter(|(from, to)| from != to));
    }
}

// MARK: Artists
/// Insert or update the artist with a name
pub fn put_artist(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    name: &str,
    sort_name: Option<&str>,
    musicbrainz_id: Option<&str>,
) -> Result<Uuid> {
    let identity = identity(&[name]);
    let is_first = changes.name(ItemType::Artist, &identity);
    let old = find_by::<Artist>(db, "identity", identity.clone())?;
    if let Some(old) = &old
        && !is_first
    {
        return Ok(old.id);
    }
    let old = old.unwrap_or_else(|| Artist {
        identity,
        ..Default::default()
    });
    let artist = Artist {
        name: name.to_string(),
        sort_name: sort_key(sort_name.unwrap_or(name)),
        musicbrainz_id: musicbrainz_id
            .map(ToString::to_string)
            .or_else(|| old.musicbrainz_id.clone()),
        search: search_text(name),
        ..old.clone()
    };
    let id = artist.id;
    // The albums are sorted on the name of their first artist
    if artist.sort_name != old.sort_name {
        changes.albums.extend(all::<Uuid>(
            db,
            "SELECT album_id FROM album_artists WHERE artist_id = ?",
            id,
        )?);
    }
    save(db, revisions, artist, false)?;
    Ok(id)
}

// MARK: Albums
/// Insert or update an album, the identity decides which one. The details that come from its tracks
/// are set when it is refreshed.
pub fn put_album(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    album: Album,
    artist_ids: &[Uuid],
) -> Result<Uuid> {
    let is_first = changes.name(ItemType::Album, &album.identity);
    let old = find_by::<Album>(db, "identity", album.identity.clone())?;
    let id = match old {
        Some(old) if !is_first => old.id,
        Some(old) => {
            let id = old.id;
            let artists = links(db, ALBUM_ARTISTS, id)?;
            changes.moved(&artists, artist_ids);
            let album = Album {
                title: album.title,
                sort_title: album.sort_title,
                artist: album.artist,
                search: album.search,
                ..old
            };
            save(db, revisions, album, artists != artist_ids)?;
            set_links(db, ALBUM_ARTISTS, id, artist_ids)?;
            id
        }
        None => {
            let id = album.id;
            save(db, revisions, album, true)?;
            set_links(db, ALBUM_ARTISTS, id, artist_ids)?;
            id
        }
    };
    changes.albums.insert(id);
    Ok(id)
}

// MARK: Tracks
/// Insert or update a track by its id
pub fn put_track(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    track: Track,
    artist_ids: &[Uuid],
    genres: &[String],
) -> Result<()> {
    let id = track.id;
    if let Some(old) = find::<Track>(db, id)? {
        changes.moved(&[old.album_id], &[track.album_id]);
        changes.albums.insert(old.album_id);
    }
    changes.albums.insert(track.album_id);

    let mut genre_ids = Vec::new();
    for genre in genres {
        let genre_id = put_genre(db, revisions, genre)?;
        if !genre_ids.contains(&genre_id) {
            genre_ids.push(genre_id);
        }
    }
    let artists = links(db, TRACK_ARTISTS, id)?;
    changes.moved(&artists, artist_ids);
    save(db, revisions, track, artists != artist_ids)?;
    set_links(db, TRACK_ARTISTS, id, artist_ids)?;
    set_links(db, TRACK_GENRES, id, &genre_ids)?;
    Ok(())
}

fn put_genre(db: &Connection, revisions: &Revisions, name: &str) -> Result<Uuid> {
    let identity = identity(&[name]);
    if let Some(id) =
        db.query_first("SELECT id FROM genres WHERE identity = ?", identity.clone())?
    {
        return Ok(id);
    }
    let id = Uuid::now_v7();
    db.execute(
        "INSERT INTO genres (id, identity, name, created_at) VALUES (?, ?, ?, ?)",
        (id, identity, name.to_string(), revisions.now),
    )?;
    Ok(id)
}

// MARK: Links
/// A table that links rows to an ordered list of other rows, with their id columns
pub type LinkTable = (&'static str, &'static str, &'static str);

/// The artists of albums
pub const ALBUM_ARTISTS: LinkTable = ("album_artists", "album_id", "artist_id");
/// The artists of tracks
pub const TRACK_ARTISTS: LinkTable = ("track_artists", "track_id", "artist_id");
/// The genres of tracks
pub const TRACK_GENRES: LinkTable = ("track_genres", "track_id", "genre_id");

/// The ids that a row is linked to
pub fn links(db: &Connection, (table, owner, item): LinkTable, id: Uuid) -> Result<Vec<Uuid>> {
    all(
        db,
        format!("SELECT {item} FROM {table} WHERE {owner} = ? ORDER BY position"),
        id,
    )
}

/// Replace the ids that a row is linked to. Save the row with `changed` when they are different.
pub fn set_links(db: &Connection, link_table: LinkTable, id: Uuid, ids: &[Uuid]) -> Result<()> {
    if links(db, link_table, id)? == ids {
        return Ok(());
    }
    let (table, owner, item) = link_table;
    db.execute(format!("DELETE FROM {table} WHERE {owner} = ?"), id)?;
    for (position, item_id) in (0_i64..).zip(ids) {
        db.execute(
            format!("INSERT INTO {table} ({owner}, {item}, position) VALUES (?, ?, ?)"),
            (id, *item_id, position),
        )?;
    }
    Ok(())
}

// MARK: Deleting
/// Delete a synced row with its likes and remember that for syncing clients. `user_id` is the owner
/// of a playlist, and none for the library.
pub fn delete(
    db: &Connection,
    revisions: &mut Revisions,
    item_type: ItemType,
    id: Uuid,
    user_id: Option<Uuid>,
) -> Result<()> {
    let Some(table) = item_type.table() else {
        return Ok(());
    };
    if item_type == ItemType::Track {
        for playlist_id in all::<Uuid>(
            db,
            "SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id = ?",
            id,
        )? {
            db.execute(
                "UPDATE playlists SET revision = ? WHERE id = ?",
                (revisions.next(), playlist_id),
            )?;
        }
        // So importing its playlist again queues it again
        db.execute("DELETE FROM import_queue WHERE item_id = ?", id)?;
    }
    db.execute(format!("DELETE FROM {table} WHERE id = ?"), id)?;
    for table in ["likes", "pins"] {
        db.execute(
            format!("DELETE FROM {table} WHERE item_type = ? AND item_id = ?"),
            (item_type, id),
        )?;
    }
    db.execute(
        "INSERT OR REPLACE INTO deletions (id, user_id, item_type, revision) VALUES (?, ?, ?, ?)",
        (id, user_id, item_type, revisions.next()),
    )?;
    Ok(())
}

/// Delete the albums, artists and genres without tracks. When all the tracks moved to another album
/// or artist, it gets the likes.
pub fn remove_unused(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
) -> Result<()> {
    for (item_type, query) in [
        (
            ItemType::Album,
            "SELECT id FROM albums WHERE id NOT IN (SELECT album_id FROM tracks)",
        ),
        (
            ItemType::Artist,
            "SELECT id FROM artists WHERE id NOT IN (SELECT artist_id FROM album_artists)
                AND id NOT IN (SELECT artist_id FROM track_artists)",
        ),
    ] {
        for id in all::<Uuid>(db, query, ())? {
            if let Some(target) = changes.moved.get(&id) {
                move_likes(db, revisions, item_type, id, *target)?;
            }
            delete(db, revisions, item_type, id, None)?;
            changes.albums.remove(&id);
        }
    }
    db.execute(
        "DELETE FROM genres WHERE id NOT IN (SELECT genre_id FROM track_genres)",
        (),
    )?;
    Ok(())
}

pub(crate) fn move_likes(
    db: &Connection,
    revisions: &mut Revisions,
    item_type: ItemType,
    from: Uuid,
    to: Uuid,
) -> Result<()> {
    let to = id_literal(to);
    db.execute(
        format!(
            "INSERT INTO likes (user_id, item_type, item_id, liked, revision, updated_at)
                SELECT user_id, item_type, {to}, 1, ?, updated_at FROM likes
                WHERE item_type = ? AND item_id = ? AND liked = 1
            ON CONFLICT DO UPDATE SET liked = 1, revision = excluded.revision, updated_at = excluded.updated_at
                WHERE liked = 0 AND excluded.updated_at > updated_at"
        ),
        (revisions.next(), item_type, from),
    )?;
    db.execute(
        format!("UPDATE OR IGNORE pins SET item_id = {to} WHERE item_type = ? AND item_id = ?"),
        (item_type, from),
    )?;
    Ok(())
}

/// Delete the tracks of which the file is gone, with their user data
pub fn forget_missing(database: &Connection) -> Result<()> {
    forget(database, "missing_at IS NOT NULL")
}

/// Delete the catalog tracks with their user data, and look up the releases of the artists again
pub fn forget_catalog(database: &Connection) -> Result<()> {
    forget(database, "catalog = 1 AND remote = 0")?;
    database.execute("UPDATE artists SET catalog_checked_at = NULL", ())?;
    Ok(())
}

fn forget(database: &Connection, condition: &str) -> Result<()> {
    loop {
        let ids = all::<Uuid>(
            database,
            format!("SELECT id FROM tracks WHERE {condition} LIMIT {BATCH_SIZE}"),
            (),
        )?;
        if ids.is_empty() {
            break;
        }
        change(database, |db, revisions| {
            for id in ids {
                delete(db, revisions, ItemType::Track, id, None)?;
            }
            Ok(())
        })?;
    }
    change(database, |db, revisions| {
        remove_unused(db, revisions, &mut Changes::default())
    })
}

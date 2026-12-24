/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;

use anyhow::Result;
use bsql::Connection;
use uuid::Uuid;

use crate::database::{all, change, find, save};
use crate::library::{ALBUM_ARTISTS, BATCH_SIZE, Changes, Revisions, links};
use crate::models::{Album, AlbumKind, Artist, Track, TrackMetadata};
use crate::scanner::parent;
use crate::scanner::walk::image_rank;

// MARK: Folder covers
/// The best image of each folder, for its albums or for the artist whose albums are in it
struct FolderCovers(HashMap<String, (usize, String)>);

impl FolderCovers {
    fn new(database: &Connection, is_artist: bool) -> Result<Self> {
        let mut covers = HashMap::<String, (usize, String)>::new();
        for (path, cover_id) in all::<(String, String)>(
            database,
            "SELECT path, cover_id FROM images WHERE cover_id IS NOT NULL",
            (),
        )? {
            let Some(rank) = image_rank(&path, is_artist) else {
                continue;
            };
            let folder = parent(&path).to_string();
            if covers.get(&folder).is_none_or(|(other, _)| rank < *other) {
                covers.insert(folder, (rank, cover_id));
            }
        }
        Ok(Self(covers))
    }
}

// MARK: Albums
/// Set the details of the changed albums that come from their tracks
pub(crate) fn refresh_albums(database: &Connection, changes: &Changes) -> Result<()> {
    let covers = FolderCovers::new(database, false)?;
    let albums = changes.albums.iter().copied().collect::<Vec<_>>();
    for ids in albums.chunks(BATCH_SIZE) {
        change(database, |db, revisions| {
            for id in ids {
                refresh_album(db, revisions, &covers, *id)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn refresh_album(
    db: &Connection,
    revisions: &mut Revisions,
    covers: &FolderCovers,
    id: Uuid,
) -> Result<()> {
    let Some(mut album) = find::<Album>(db, id)? else {
        return Ok(());
    };
    // The details of the files win from those of the catalog
    let tracks = all::<Track>(
        db,
        format!(
            "SELECT {} FROM tracks WHERE album_id = ? AND missing_at IS NULL ORDER BY catalog, disc, track, path",
            Track::columns()
        ),
        id,
    )?;
    // The details of an album without files are kept, they come back with the files
    if tracks.is_empty() {
        return Ok(());
    }
    let metadata = tracks
        .iter()
        .map(|track| serde_json::from_str::<TrackMetadata>(&track.metadata))
        .collect::<Result<Vec<_>, _>>()?;
    let text = |field: fn(&TrackMetadata) -> &Option<String>| {
        metadata.iter().find_map(|metadata| field(metadata).clone())
    };
    album.date = text(|metadata| &metadata.date);
    album.year = metadata
        .iter()
        .find_map(|metadata| metadata.year)
        .map(Into::into);
    album.label = text(|metadata| &metadata.label);
    album.copyright = text(|metadata| &metadata.copyright);
    album.musicbrainz_id = text(|metadata| &metadata.musicbrainz_album_id);
    album.compilation = metadata.iter().any(|metadata| metadata.compilation);
    album.kind = album_kind(&album.title, &tracks, &metadata);
    // The connected server already found the cover, and its images are not in the music folder
    if album.cover_id.is_none() || !tracks.iter().any(|track| track.remote) {
        album.cover_id = tracks
            .iter()
            .filter_map(|track| covers.0.get(parent(track.path.as_deref()?)))
            .map(|(_, cover_id)| cover_id)
            .next()
            .or_else(|| tracks.iter().find_map(|track| track.cover_id.as_ref()))
            .cloned();
    }
    let artist = links(db, ALBUM_ARTISTS, id)?
        .first()
        .map(|artist_id| find::<Artist>(db, *artist_id))
        .transpose()?
        .flatten()
        .unwrap_or_default();
    album.set_sort_artist(&artist.sort_name);
    save(db, revisions, album, false)
}

/// The release type tag of MusicBrainz tells the kind, else the title like Apple Music writes it,
/// else the number of tracks and duration when all the tracks are there
fn album_kind(title: &str, tracks: &[Track], metadata: &[TrackMetadata]) -> AlbumKind {
    let release_type = metadata
        .iter()
        .flat_map(|metadata| &metadata.extra)
        .find(|(name, _)| {
            let name = name.replace([' ', '_'], "").to_uppercase();
            name == "RELEASETYPE" || name == "MUSICBRAINZALBUMTYPE"
        })
        .and_then(|(_, values)| values.first())
        .map(|value| value.to_lowercase());
    if let Some(release_type) = release_type {
        return match release_type.split([';', '/', ',']).next().map(str::trim) {
            Some("single") => AlbumKind::Single,
            Some("ep") => AlbumKind::Ep,
            _ => AlbumKind::Album,
        };
    }
    if title.ends_with(" - Single") {
        return AlbumKind::Single;
    }
    if title.ends_with(" - EP") || title.ends_with(" EP") {
        return AlbumKind::Ep;
    }
    let is_complete = tracks[0].track_total == Some(tracks.len() as i64);
    let duration_ms = tracks.iter().map(|track| track.duration_ms).sum::<i64>();
    match tracks.len() {
        1..=3 if is_complete && duration_ms < 30 * 60 * 1000 => AlbumKind::Single,
        4..=6 if is_complete && duration_ms < 30 * 60 * 1000 => AlbumKind::Ep,
        _ => AlbumKind::Album,
    }
}

// MARK: Artists
/// Set the covers of all the artists: the image in their folder, else their photo from Spotify, else
/// the cover of their newest album, else that of the newest album they appear on
pub(crate) fn refresh_artists(database: &Connection) -> Result<()> {
    let mut covers = HashMap::new();
    for (folder, (_, cover_id)) in FolderCovers::new(database, true)?.0 {
        for (path, artist_id) in all::<(String, Uuid)>(
            database,
            "SELECT t.path, aa.artist_id FROM tracks t
                JOIN album_artists aa ON aa.album_id = t.album_id AND aa.position = 0
                WHERE t.path >= ? AND t.path < ?",
            folder_range(&folder),
        )? {
            if parent(parent(&path)) == folder && path.contains('/') {
                covers.insert(artist_id, cover_id.clone());
            }
        }
    }

    let newest_album = |table: &str, id: &str| {
        format!(
            "(SELECT a.cover_id FROM {table} JOIN albums a ON a.id = {id}
                WHERE l.artist_id = ar.id AND a.cover_id IS NOT NULL ORDER BY a.date DESC, a.id LIMIT 1)"
        )
    };
    // The connected server already found the covers of its artists
    let artists = all::<(Uuid, Option<String>, Option<String>)>(
        database,
        format!(
            "SELECT ar.id, ar.cover_id, COALESCE(ar.image_id, {}, {}) FROM artists ar WHERE ar.cover_id IS NULL
                OR ar.id NOT IN (SELECT l.artist_id FROM album_artists l
                        JOIN tracks t ON t.album_id = l.album_id WHERE t.remote = 1
                    UNION SELECT l.artist_id FROM track_artists l
                        JOIN tracks t ON t.id = l.track_id WHERE t.remote = 1)",
            newest_album("album_artists l", "l.album_id"),
            newest_album(
                "track_artists l JOIN tracks t ON t.id = l.track_id",
                "t.album_id"
            ),
        ),
        (),
    )?
    .into_iter()
    .map(|(id, old, new)| (id, old, covers.remove(&id).or(new)))
    .filter(|(_, old, new)| old != new)
    .collect::<Vec<_>>();
    for artists in artists.chunks(BATCH_SIZE) {
        change(database, |db, revisions| {
            for (id, _, cover_id) in artists {
                db.execute(
                    "UPDATE artists SET cover_id = ?, revision = ?, updated_at = ? WHERE id = ?",
                    (cover_id.clone(), revisions.next(), revisions.now, *id),
                )?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

// MARK: Utils
/// The first path in a folder and the first path after it
pub(super) fn folder_range(folder: &str) -> (String, String) {
    if folder.is_empty() {
        (String::new(), "\u{10ffff}".to_string())
    } else {
        // A zero comes after a slash
        (format!("{folder}/"), format!("{folder}0"))
    }
}

/// Whether the library was changed by a scan that did not finish
pub(super) fn is_unfinished(database: &Connection) -> Result<bool> {
    Ok(database
        .query_first::<String>(
            "SELECT value FROM settings WHERE key = 'scan_unfinished'",
            (),
        )?
        .is_some())
}

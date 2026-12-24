/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;

use anyhow::Result;
use audio_metadata::Metadata;
use bsql::Connection;
use jiff::Timestamp;
use uuid::Uuid;

use crate::database::{find, find_by};
use crate::file_name;
use crate::library::{Changes, Revisions, put_album, put_artist, put_track};
use crate::models::{Album, Track, TrackMetadata};
use crate::scanner::parent;
use crate::scanner::walk::File;
use crate::text::{identity, search_text, sort_key};

const UNKNOWN_ARTIST: &str = "Unknown Artist";
const VARIOUS_ARTISTS: &str = "Various Artists";
const MAX_DURATION_DIFFERENCE: i64 = 3000;

/// A new or changed file with its metadata
pub(super) struct ReadFile {
    pub file: File,
    pub metadata: Metadata,
    pub cover_id: Option<String>,
}

// MARK: Lost tracks
/// The tracks without a file by their identity, to find the ones that moved
#[derive(Default)]
pub(super) struct LostTracks(HashMap<String, Vec<LostTrack>>);

pub(super) struct LostTrack {
    pub id: Uuid,
    pub duration_ms: i64,
    pub size: i64,
    /// Whether it is gone since the previous scan
    pub is_new: bool,
}

impl LostTracks {
    pub(super) fn insert(&mut self, identity: String, track: LostTrack) {
        self.0.entry(identity).or_default().push(track);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether there are tracks that are gone since the previous scan
    pub(super) fn has_new(&self) -> bool {
        self.0.values().flatten().any(|track| track.is_new)
    }

    /// Take the track that a new file is, preferably one with the same size
    fn take(&mut self, identity: &str, duration_ms: i64, size: i64) -> Option<Uuid> {
        let tracks = self.0.get_mut(identity)?;
        let (index, _) = tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| is_same_duration(track.duration_ms, duration_ms))
            .min_by_key(|(_, track)| track.size != size)?;
        Some(tracks.swap_remove(index).id)
    }

    /// The tracks that are gone since the previous scan
    pub(super) fn into_new(self) -> Vec<Uuid> {
        self.0
            .into_values()
            .flatten()
            .filter(|track| track.is_new)
            .map(|track| track.id)
            .collect()
    }
}

/// Whether two files with the same identity are the same track
pub const fn is_same_duration(a: i64, b: i64) -> bool {
    (a - b).abs() <= MAX_DURATION_DIFFERENCE
}

// MARK: Saving
/// Save a file as track with its album, artists and genres
pub(super) fn save_file(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    lost_tracks: &mut LostTracks,
    music_folder: &str,
    is_first_scan: bool,
    file: ReadFile,
) -> Result<()> {
    let ReadFile {
        file,
        mut metadata,
        cover_id,
    } = file;
    let folder = parent(&file.path);
    let file_name = file.path[folder.len()..].trim_start_matches('/');
    let file_name = file_name
        .rsplit_once('.')
        .map_or(file_name, |(name, _)| name);
    if metadata.title.is_none() && metadata.artist.is_none() && metadata.artists.is_empty() {
        let tags = file_name::parse(file_name);
        metadata.title = Some(tags.title);
        metadata.artists.extend(tags.artist);
        metadata.album = metadata.album.or(tags.album);
        metadata.disc = metadata.disc.or(tags.disc);
        metadata.track = metadata.track.or(tags.track);
    }

    // Names for the tags that are not there
    let artists = if metadata.artists.is_empty() {
        vec![UNKNOWN_ARTIST.to_string()]
    } else {
        metadata.artists.clone()
    };
    let artist = metadata
        .artist
        .clone()
        .unwrap_or_else(|| artists.join(", "));
    let album_artists = if !metadata.album_artists.is_empty() {
        metadata.album_artists.clone()
    } else if metadata.compilation {
        vec![VARIOUS_ARTISTS.to_string()]
    } else {
        vec![artists[0].clone()]
    };
    let album_artist = metadata
        .album_artist
        .clone()
        .unwrap_or_else(|| album_artists[0].clone());
    let album_title = metadata.album.clone().unwrap_or_else(|| {
        let name = folder.rsplit('/').next().unwrap_or_default();
        let name = if name.is_empty() { music_folder } else { name };
        name.to_string()
    });
    let title = metadata
        .title
        .clone()
        .unwrap_or_else(|| file_name.to_string());
    let disc = metadata.disc.filter(|disc| *disc > 0).unwrap_or(1);
    let number = metadata.track.unwrap_or(0);
    let duration_ms = metadata
        .duration
        .map_or(0, |duration| duration.as_millis() as i64);
    let album_identity = identity(&[&album_artists[0], &album_title]);
    let identity = identity(&[
        &album_artists[0],
        &album_title,
        &disc.to_string(),
        &number.to_string(),
        &title,
    ]);

    // The row with this path, else the track that moved to it, else a new one
    let mut track = match find_by::<Track>(db, "path", file.path.clone())? {
        Some(track) => track,
        None => match lost_tracks.take(&identity, duration_ms, file.size) {
            Some(id) => find::<Track>(db, id)?.unwrap_or_default(),
            None => Track {
                // The files that were there before the server are not all added now
                created_at: Timestamp::from_second(file.modified_at / 1000)
                    .ok()
                    .filter(|modified_at| is_first_scan && *modified_at < revisions.now)
                    .unwrap_or(revisions.now),
                ..Default::default()
            },
        },
    };

    let musicbrainz = &metadata.musicbrainz;
    let mut put_artists = |names: &[String], sort: &Option<String>, ids: &[String]| {
        let mut artist_ids = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let sort = sort.as_deref().filter(|_| names.len() == 1);
            let id = ids.get(index).filter(|_| names.len() == ids.len());
            let id = put_artist(db, revisions, changes, name, sort, id.map(String::as_str))?;
            if !artist_ids.contains(&id) {
                artist_ids.push(id);
            }
        }
        anyhow::Ok(artist_ids)
    };
    let album_artist_ids = put_artists(
        &album_artists,
        &metadata.album_artist_sort,
        &musicbrainz.release_artist_ids,
    )?;
    let artist_ids = put_artists(&artists, &metadata.artist_sort, &musicbrainz.artist_ids)?;
    let album = Album {
        identity: album_identity,
        sort_title: sort_key(metadata.album_sort.as_deref().unwrap_or(&album_title)),
        search: search_text(&format!("{album_title} {album_artist}")),
        title: album_title.clone(),
        artist: album_artist,
        created_at: track.created_at,
        ..Default::default()
    };
    track.album_id = put_album(db, revisions, changes, album, &album_artist_ids)?;

    track.identity = identity;
    track.sort_title = sort_key(metadata.title_sort.as_deref().unwrap_or(&title));
    track.search = search_text(&format!("{title} {artist} {album_title}"));
    track.title = title;
    track.artist = artist;
    track.disc = disc.into();
    track.disc_total = metadata.disc_total.map(Into::into);
    track.track = number.into();
    track.track_total = metadata.track_total.map(Into::into);
    track.duration_ms = duration_ms;
    track.codec = metadata.codec.into();
    track.bitrate = metadata.bitrate.map(Into::into);
    track.sample_rate = Some(metadata.sample_rate.into());
    track.channels = Some(metadata.channels.into());
    track.explicit = metadata.explicit;
    track.cover_id = cover_id;
    track.path = Some(file.path);
    // A download that the user changed is not deleted by the desktop app anymore
    track.downloaded &= (track.size, track.modified_at) == (file.size, file.modified_at);
    track.size = file.size;
    track.modified_at = file.modified_at;
    track.missing_at = None;
    // A catalog track gets its file, in the desktop app it stays the same as on the server
    track.catalog &= track.remote;
    let genres = metadata.genres.clone();
    track.metadata = serde_json::to_string(&TrackMetadata::from(metadata))?;
    put_track(db, revisions, changes, track, &artist_ids, &genres)
}

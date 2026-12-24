/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;

use audio_metadata::Metadata;
use serde::{Deserialize, Serialize};

/// All the metadata of a file that is not in [`crate::models::Track`]
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackMetadata {
    /// Number of tracks on the disc
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_total: Option<u32>,
    /// Number of discs
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_total: Option<u32>,
    /// Release date as written
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Release year
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    /// Genres
    pub genres: Vec<String>,
    /// Composers
    pub composers: Vec<String>,
    /// Beats per minute
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpm: Option<f64>,
    /// International Standard Recording Code
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    /// Comment
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// Lyrics
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<String>,
    /// Copyright notice
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    /// Record label
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the album is a compilation of various artists
    pub compilation: bool,
    /// ReplayGain of the track in dB
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_gain_db: Option<f64>,
    /// Peak of the track, where 1 is full scale
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_peak: Option<f64>,
    /// ReplayGain of the album in dB
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_gain_db: Option<f64>,
    /// Peak of the album, where 1 is full scale
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_peak: Option<f64>,
    /// MusicBrainz recording id
    #[serde(skip_serializing_if = "Option::is_none")]
    pub musicbrainz_track_id: Option<String>,
    /// MusicBrainz release id
    #[serde(skip_serializing_if = "Option::is_none")]
    pub musicbrainz_album_id: Option<String>,
    /// The remaining text tags by name
    pub extra: BTreeMap<String, Vec<String>>,
}

impl From<Metadata> for TrackMetadata {
    fn from(metadata: Metadata) -> Self {
        let gain = metadata.replay_gain;
        let musicbrainz = metadata.musicbrainz;
        let mut extra = BTreeMap::<String, Vec<String>>::new();
        let unused = [
            ("ORIGINALDATE", metadata.original_date),
            ("TITLESORT", metadata.title_sort),
            ("ARTISTSORT", metadata.artist_sort),
            ("ALBUMSORT", metadata.album_sort),
            ("ALBUMARTISTSORT", metadata.album_artist_sort),
            ("COMPOSERSORT", metadata.composer_sort),
            ("MUSICBRAINZ_RELEASETRACKID", musicbrainz.track_id),
            ("MUSICBRAINZ_RELEASEGROUPID", musicbrainz.release_group_id),
            ("MUSICBRAINZ_WORKID", musicbrainz.work_id),
        ];
        let ids = [
            ("MUSICBRAINZ_ARTISTID", musicbrainz.artist_ids),
            ("MUSICBRAINZ_ALBUMARTISTID", musicbrainz.release_artist_ids),
        ];
        let tags = unused
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_string(), value?)))
            .chain(
                ids.into_iter()
                    .flat_map(|(name, ids)| ids.into_iter().map(move |id| (name.to_string(), id))),
            )
            .chain(metadata.extra);
        for (name, value) in tags {
            extra.entry(name).or_default().push(value);
        }
        Self {
            track_total: metadata.track_total,
            disc_total: metadata.disc_total,
            date: metadata.date,
            year: metadata.year,
            genres: metadata.genres,
            composers: metadata.composers,
            bpm: metadata.bpm.map(round),
            isrc: metadata.isrc,
            comment: metadata.comment,
            lyrics: metadata.lyrics,
            copyright: metadata.copyright,
            label: metadata.label,
            compilation: metadata.compilation,
            track_gain_db: gain.track_gain.map(round),
            track_peak: gain.track_peak.map(round),
            album_gain_db: gain.album_gain.map(round),
            album_peak: gain.album_peak.map(round),
            musicbrainz_track_id: musicbrainz.recording_id,
            musicbrainz_album_id: musicbrainz.release_id,
            extra,
        }
    }
}

/// Without the digits that a 32-bit float does not have
fn round(value: f32) -> f64 {
    (f64::from(value) * 1e6).round() / 1e6
}

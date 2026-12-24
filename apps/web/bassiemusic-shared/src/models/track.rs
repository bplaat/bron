/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;

// MARK: Track
/// A track, which is a file in the music folder, on the connected server or only in the catalog
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct Track {
    /// Random id
    pub id: Uuid,
    /// Id of the album
    pub album_id: Uuid,
    /// See [`crate::text::identity`]
    pub identity: String,
    /// Title
    pub title: String,
    /// Title to sort by
    pub sort_title: String,
    /// Artist credit as written in the file
    pub artist: String,
    /// Disc number, 1 when it is unknown
    pub disc: i64,
    /// Number of discs
    pub disc_total: Option<i64>,
    /// Track number, 0 when it is unknown
    pub track: i64,
    /// Number of tracks on the disc
    pub track_total: Option<i64>,
    /// Playing time in milliseconds
    pub duration_ms: i64,
    /// Audio codec
    pub codec: Codec,
    /// Average bits per second
    pub bitrate: Option<i64>,
    /// Samples per second
    pub sample_rate: Option<i64>,
    /// Number of audio channels
    pub channels: Option<i64>,
    /// Whether the lyrics are explicit
    pub explicit: Option<bool>,
    /// Id of the picture in the file, see [`crate::covers::Covers`]
    pub cover_id: Option<String>,
    /// Path relative to the music folder with `/` separators, none when it is only on the server
    pub path: Option<String>,
    /// Size of the file in bytes
    pub size: i64,
    /// Modified time of the file in milliseconds
    pub modified_at: i64,
    /// When the file was gone
    pub missing_at: Option<Timestamp>,
    /// Whether it is on the server a desktop app is connected to
    pub remote: bool,
    /// Whether the desktop app downloaded the file
    pub downloaded: bool,
    /// Whether it is only known from the catalog of Deezer or Spotify, so no file has it yet. In
    /// the desktop app: whether the connected server has no file of it.
    pub catalog: bool,
    /// See [`crate::text::search_text`]
    pub search: String,
    /// Value of the revision counter at the last change
    pub revision: i64,
    /// When it was added
    pub created_at: Timestamp,
    /// When it was last changed
    pub updated_at: Timestamp,
    /// A [`crate::models::TrackMetadata`] JSON object
    pub metadata: String,
}

impl Default for Track {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            album_id: Uuid::nil(),
            identity: String::new(),
            title: String::new(),
            sort_title: String::new(),
            artist: String::new(),
            disc: 1,
            disc_total: None,
            track: 0,
            track_total: None,
            duration_ms: 0,
            codec: Codec::Mp3,
            bitrate: None,
            sample_rate: None,
            channels: None,
            explicit: None,
            cover_id: None,
            path: None,
            size: 0,
            modified_at: 0,
            missing_at: None,
            remote: false,
            downloaded: false,
            catalog: false,
            search: String::new(),
            revision: 0,
            created_at: now,
            updated_at: now,
            metadata: String::new(),
        }
    }
}

// MARK: Codec
/// Audio codec of a file, which also tells the container
#[derive(Clone, Copy, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::Codec)]
#[from_enum(audio_metadata::Codec, only_from)]
pub enum Codec {
    /// MP3
    Mp3 = 0,
    /// AAC in M4A
    Aac = 1,
    /// Vorbis in Ogg
    Vorbis = 2,
    /// Opus in Ogg
    Opus = 3,
}

impl Codec {
    /// File extension of most files with it, Opus can also be in WebM
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Aac => "m4a",
            Self::Vorbis => "ogg",
            Self::Opus => "opus",
        }
    }
}

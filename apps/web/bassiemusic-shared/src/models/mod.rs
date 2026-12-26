/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The rows of the database.

use bsql::FromValue;
use from_derive::FromEnum;
use serde::Deserialize;
use validate::Validate;

use crate::api;
pub use crate::models::album::{Album, AlbumKind};
pub use crate::models::artist::Artist;
pub use crate::models::metadata::TrackMetadata;
pub use crate::models::playlist::Playlist;
pub use crate::models::track::{Codec, Track};

mod album;
mod artist;
mod metadata;
pub(crate) mod playlist;
mod track;

// MARK: ItemType
/// What a like, pin or deletion is about
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, FromValue, FromEnum)]
#[from_enum(api::ItemType)]
pub enum ItemType {
    /// An artist
    Artist = 0,
    /// An album
    Album = 1,
    /// A track
    Track = 2,
    /// A playlist
    Playlist = 3,
    /// Everything
    Library = 4,
}

impl ItemType {
    /// The table with the items, the library is none
    pub(crate) const fn table(self) -> Option<&'static str> {
        match self {
            Self::Artist => Some("artists"),
            Self::Album => Some("albums"),
            Self::Track => Some("tracks"),
            Self::Playlist => Some("playlists"),
            Self::Library => None,
        }
    }
}

// MARK: IndexQuery
/// The query parameters of all the lists
#[derive(Deserialize, Validate)]
#[serde(default)]
pub(crate) struct IndexQuery {
    #[validate(length(max = 256))]
    pub q: String,
    #[validate(range(min = 1, max = 1_000_000))]
    pub page: i64,
    #[validate(range(min = 1, max = 500))]
    pub limit: i64,
    pub sort: Sort,
    pub liked: bool,
    pub album_artists: bool,
    pub artist_id: Option<uuid::Uuid>,
    pub genre_id: Option<uuid::Uuid>,
}

impl Default for IndexQuery {
    fn default() -> Self {
        Self {
            q: String::new(),
            page: 1,
            limit: 50,
            sort: Sort::Default,
            liked: false,
            album_artists: true,
            artist_id: None,
            genre_id: None,
        }
    }
}

/// The sorts of all the lists, a list answers 400 to the ones it does not have
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sort {
    #[serde(skip)]
    Default,
    Name,
    NameDesc,
    Title,
    TitleDesc,
    Artist,
    ArtistDesc,
    Date,
    DateDesc,
    Plays,
    PlaysDesc,
    CreatedAt,
    CreatedAtDesc,
}

// MARK: Validate
impl From<validate::Report> for api::Report {
    fn from(report: validate::Report) -> Self {
        Self(report.0)
    }
}

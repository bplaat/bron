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

// MARK: Album
/// An album, identified by its first album artist and title
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct Album {
    /// Random id
    pub id: Uuid,
    /// See [`crate::text::identity`]
    pub identity: String,
    /// Title
    pub title: String,
    /// Title to sort by
    pub sort_title: String,
    /// Artist credit as written in the files
    pub artist: String,
    /// See [`Album::set_sort_artist`]
    pub sort_artist: String,
    /// Album, EP or single
    pub kind: AlbumKind,
    /// Release date as written in the files
    pub date: Option<String>,
    /// Release year
    pub year: Option<i64>,
    /// Whether it has tracks of various artists
    pub compilation: bool,
    /// Record label
    pub label: Option<String>,
    /// Copyright notice
    pub copyright: Option<String>,
    /// MusicBrainz release id
    pub musicbrainz_id: Option<String>,
    /// Id of the cover, see [`crate::covers::Covers`]
    pub cover_id: Option<String>,
    /// See [`crate::text::search_text`]
    pub search: String,
    /// Value of the revision counter at the last change
    pub revision: i64,
    /// When it was added
    pub created_at: Timestamp,
    /// When it was last changed
    pub updated_at: Timestamp,
}

impl Album {
    /// Set the text that sorts albums on artist, date and title
    pub fn set_sort_artist(&mut self, artist_sort_name: &str) {
        // The unit separator sorts before all text, so names that start with another name are after it
        self.sort_artist = format!(
            "{artist_sort_name}\u{1f}{}\u{1f}{}",
            self.date.as_deref().unwrap_or_default(),
            self.sort_title
        );
    }
}

impl Default for Album {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            identity: String::new(),
            title: String::new(),
            sort_title: String::new(),
            artist: String::new(),
            sort_artist: String::new(),
            kind: AlbumKind::Album,
            date: None,
            year: None,
            compilation: false,
            label: None,
            copyright: None,
            musicbrainz_id: None,
            cover_id: None,
            search: String::new(),
            revision: 0,
            created_at: now,
            updated_at: now,
        }
    }
}

// MARK: AlbumKind
/// The kind of a release
#[derive(Clone, Copy, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::AlbumKind)]
pub enum AlbumKind {
    /// Full album
    Album = 0,
    /// Extended play
    Ep = 1,
    /// Single
    Single = 2,
}

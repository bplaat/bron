/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use jiff::Timestamp;
use uuid::Uuid;

/// An artist, identified by its name
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct Artist {
    /// Random id
    pub id: Uuid,
    /// See [`crate::text::identity`]
    pub identity: String,
    /// Name
    pub name: String,
    /// Name to sort by
    pub sort_name: String,
    /// MusicBrainz artist id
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

impl Default for Artist {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            identity: String::new(),
            name: String::new(),
            sort_name: String::new(),
            musicbrainz_id: None,
            cover_id: None,
            search: String::new(),
            revision: 0,
            created_at: now,
            updated_at: now,
        }
    }
}

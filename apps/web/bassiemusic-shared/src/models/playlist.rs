/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::FromRow;
use jiff::Timestamp;
use uuid::Uuid;

/// A playlist of a user
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct Playlist {
    /// Random id
    pub id: Uuid,
    /// Id of the owner
    pub user_id: Uuid,
    /// Name
    pub name: String,
    /// Whether all users can see it
    pub public: bool,
    /// Value of the revision counter at the last change
    pub revision: i64,
    /// When it was created
    pub created_at: Timestamp,
    /// When it was last changed
    pub updated_at: Timestamp,
}

// MARK: Policies
pub(crate) mod policies {
    use super::*;
    use crate::context::User;

    pub(crate) fn can_show(auth_user: &User, playlist: &Playlist) -> bool {
        playlist.public || can_update(auth_user, playlist)
    }

    pub(crate) fn can_update(auth_user: &User, playlist: &Playlist) -> bool {
        auth_user.id == playlist.user_id
    }
}

/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::{Request, Response};

use crate::Context;
pub(crate) use crate::controllers::imports::imports_google_keep;
pub(crate) use crate::controllers::notes::{
    notes_create, notes_delete, notes_index, notes_show, notes_update,
};
pub(crate) use crate::controllers::users::{
    users_notes, users_notes_archived, users_notes_archived_reorder, users_notes_create,
    users_notes_pinned, users_notes_pinned_reorder, users_notes_reorder, users_notes_trashed,
    users_notes_trashed_clear,
};

mod imports;
mod notes;
mod users;

// MARK: Handlers
pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "PlaatNotes API v",
        env!("CARGO_PKG_VERSION")
    )))
}

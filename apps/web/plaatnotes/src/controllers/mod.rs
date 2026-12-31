/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::prelude::*;

use crate::Context;
pub(crate) use crate::controllers::devices::{
    devices_delete, devices_update, users_devices, users_devices_create,
};
pub(crate) use crate::controllers::drops::{
    drops_delete, drops_file, users_drops, users_drops_create, users_drops_create_text,
    users_drops_sent,
};
pub(crate) use crate::controllers::imports::imports_google_keep;
pub(crate) use crate::controllers::notes::{
    notes_create, notes_delete, notes_index, notes_show, notes_update,
};
pub(crate) use crate::controllers::sync::users_sync;
pub(crate) use crate::controllers::users::{
    users_notes, users_notes_archived, users_notes_archived_reorder, users_notes_create,
    users_notes_pinned, users_notes_pinned_reorder, users_notes_reorder, users_notes_trashed,
    users_notes_trashed_clear,
};

pub(crate) mod devices;
pub(crate) mod drops;
mod imports;
mod notes;
mod sync;
mod users;

// MARK: Handlers
pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "PlaatNotes API v",
        env!("CARGO_PKG_VERSION")
    )))
}

/// The Firebase project of the web app, for push notifications in the browser
pub(crate) fn push_config(_: &Request, ctx: &Context) -> Result<Response> {
    Ok(Response::with_json(crate::api::PushConfigResponse {
        firebase: ctx.firebase_web_config.clone(),
    }))
}

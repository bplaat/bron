/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The requests of the API, see openapi.yaml of the server.

use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::context::{Context, User};

pub(crate) mod library;
pub mod media;
pub(crate) mod playlists;
pub(crate) mod user_data;

/// The user of a request to its own data, nobody else can see or change it
pub fn require_own_user(req: &Request, ctx: &Context) -> Result<User, HttpError> {
    authorize(req.param::<Uuid>("user_id").ok() == Some(ctx.user.id))?;
    Ok(ctx.user)
}

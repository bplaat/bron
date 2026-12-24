/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A small library of generated files and catalog tracks with test users, for the tests of the web
//! app.

use std::fs;

use anyhow::Result;
use bassiemusic_shared::{context, database, samples};
use small_web_framework::auth::Auth;

use crate::TABLES;
use crate::context::{AUTH_OPTIONS, Context};

/// A context with test users and music in a new temporary folder
pub fn context() -> Result<Context> {
    let folder = std::env::temp_dir().join(format!("bassiemusic-e2e-{}", std::process::id()));
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let music_path = folder.join("music");
    samples::write_library(&music_path)?;

    let database = database::open_memory(TABLES)?;
    let auth = Auth::new(AUTH_OPTIONS, database.clone());
    auth.seed_e2e_users()?;
    let library = context::Context::new(database, music_path, &folder.join("data"));
    library.scan(false)?;
    samples::add_catalog(&library)?;
    Ok(Context::new(auth, library))
}

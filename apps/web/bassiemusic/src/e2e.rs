/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A small library of generated files with test users, for the tests of the web app.

use std::fs;

use anyhow::Result;
use bassiemusic_shared::{context, database, samples};
use small_auth::{Auth, User, UserRole, password_hash};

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
    auth.seed_admin()?;
    for (last_name, email, role) in [
        ("User", "test@example.com", UserRole::Normal),
        ("Admin", "testadmin@example.com", UserRole::Admin),
    ] {
        auth.insert_user(User {
            first_name: "Test".to_string(),
            last_name: last_name.to_string(),
            email: email.to_string(),
            password: password_hash("password"),
            role,
            ..Default::default()
        })?;
    }
    let library = context::Context::new(database, music_path, &folder.join("data"));
    library.scan(false)?;
    Ok(Context::new(auth, library))
}

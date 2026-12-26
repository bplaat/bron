/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The settings and sync state of the app, next to those of the library.

use std::str::FromStr;

use anyhow::Result;
use bassiemusic_shared::database::first;
use bsql::Connection;

pub(crate) const MUSIC_PATH: &str = "desktop_music_path";
/// The server and account, also when the session ended
pub(crate) const SERVER_URL: &str = "desktop_server_url";
pub(crate) const SERVER_EMAIL: &str = "desktop_server_email";
pub(crate) const SERVER_USER_ID: &str = "desktop_server_user_id";
pub(crate) const SERVER_TOKEN: &str = "desktop_server_token";
/// The last revision of the server that was synced, none when everything still has to
pub(crate) const LIBRARY_CURSOR: &str = "desktop_library_cursor";
pub(crate) const USER_CURSOR: &str = "desktop_user_cursor";
/// The last revision of this app that the server has
pub(crate) const PUSHED_REVISION: &str = "desktop_pushed_revision";
pub(crate) const LAST_SYNC_AT: &str = "desktop_last_sync_at";

/// Everything that is forgotten with the account
pub(crate) const SYNC_STATE: [&str; 4] =
    [LIBRARY_CURSOR, USER_CURSOR, PUSHED_REVISION, LAST_SYNC_AT];

/// A setting, none when it is not set
pub(crate) fn get<T: FromStr>(db: &Connection, key: &str) -> Result<Option<T>> {
    let value = first::<String>(
        db,
        "SELECT value FROM settings WHERE key = ?",
        key.to_string(),
    )?;
    Ok(value.and_then(|value| value.parse().ok()))
}

/// Save or delete a setting
pub(crate) fn set(db: &Connection, key: &str, value: Option<impl ToString>) -> Result<()> {
    match value {
        Some(value) => db.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)",
            (key.to_string(), value.to_string()),
        )?,
        None => db.execute("DELETE FROM settings WHERE key = ?", key.to_string())?,
    };
    Ok(())
}

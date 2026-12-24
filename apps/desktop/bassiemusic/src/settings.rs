/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The settings and sync state of the app, next to those of the library.

use std::str::FromStr;

use anyhow::Result;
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
/// The database of the server that the cursors are of, another one is a restored backup
pub(crate) const LIBRARY_DATABASE_ID: &str = "desktop_library_database_id";
pub(crate) const USER_DATABASE_ID: &str = "desktop_user_database_id";
/// The last revision of this app that the server has
pub(crate) const PUSHED_REVISION: &str = "desktop_pushed_revision";
pub(crate) const LAST_SYNC_AT: &str = "desktop_last_sync_at";

/// Everything that is forgotten with the account
pub(crate) const SYNC_STATE: [&str; 6] = [
    LIBRARY_CURSOR,
    LIBRARY_DATABASE_ID,
    USER_CURSOR,
    USER_DATABASE_ID,
    PUSHED_REVISION,
    LAST_SYNC_AT,
];

/// A setting, none when it is not set
pub(crate) fn get<T: FromStr>(db: &Connection, key: &str) -> Result<Option<T>> {
    let value =
        db.query_first::<String>("SELECT value FROM settings WHERE key = ?", key.to_string())?;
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

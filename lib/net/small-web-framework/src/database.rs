/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use bsql::{Connection, PoolOptions, SqliteMode};

/// The folder of the data of the app in `DATA_PATH`, the working directory by default. It is created
/// when it doesn't exist.
pub fn data_path() -> Result<PathBuf> {
    let path = env::var_os("DATA_PATH").map_or_else(|| PathBuf::from("."), PathBuf::from);
    std::fs::create_dir_all(&path).with_context(|| format!("Can't create {}", path.display()))?;
    Ok(path)
}

/// Open the SQLite database of the app with write-ahead logging and foreign keys, run the
/// migrations of the app on it with `bsql::run_migrations!`. A CGI script, which handles one
/// request, gets a single connection.
pub fn open_database(path: impl AsRef<Path>) -> Result<Connection> {
    let path = path.as_ref();
    log::info!("Using database at {}", path.display());
    let pool_options = if crate::is_cgi() {
        PoolOptions::single_connection()
    } else {
        PoolOptions::default()
    };
    let database = Connection::open_sqlite(path, SqliteMode::ReadWrite, pool_options)?;
    database.execute_script("PRAGMA foreign_keys = ON")?;
    database.enable_wal_logging()?;
    Ok(database)
}

/// Open an empty in memory database with foreign keys, for tests
pub fn open_test_database() -> Result<Connection> {
    let database = Connection::open_sqlite_memory()?;
    database.execute_script("PRAGMA foreign_keys = ON")?;
    Ok(database)
}

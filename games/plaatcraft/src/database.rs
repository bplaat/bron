/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The world database, a SQLite file named after the world that every platform reads and
//! writes with these statements, so worlds move between them. It stores the seed, every
//! chunk that was loaded as [`ChunkData::encode_blocks`], the players as [`Player::encode`]
//! and the blocks whose fluid still flows. [`Connection`] is the minimal SQLite connection
//! the computers and the consoles open it with.
//!
//! [`ChunkData::encode_blocks`]: crate::world::ChunkData::encode_blocks
//! [`Player::encode`]: crate::protocol::Player::encode

#![allow(unsafe_code)]

use std::ffi::{CStr, c_int};
use std::ptr;

use libsqlite3_sys as sql;
pub use libsqlite3_sys::SQLITE_OPEN_CREATE;

use crate::protocol::{MAX_BLOB_SIZE, valid_char};

/// The longest world name in characters.
pub const MAX_NAME_LENGTH: usize = 32;

/// The `application_id` of world databases, "PLCW".
pub const APPLICATION_ID: i64 = 0x504c_4357;
/// The `user_version` of world databases.
pub const VERSION: i64 = 1;
/// Creates the tables of a world, run in a transaction.
pub const SCHEMA: &CStr = c"PRAGMA application_id=1347175255; PRAGMA user_version=1;
    CREATE TABLE IF NOT EXISTS metadata (id INTEGER PRIMARY KEY CHECK(id=1), seed INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS chunks (x INTEGER NOT NULL, z INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY(x,z));
    CREATE TABLE IF NOT EXISTS game_state (id INTEGER PRIMARY KEY CHECK(id=1), data BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS players (name BLOB PRIMARY KEY, data BLOB NOT NULL) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS fluid_updates (x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL, PRIMARY KEY(x,y,z)) WITHOUT ROWID;";
/// Reads the `application_id` and `user_version` of a database, both 0 when it's new.
pub const IDENTITY: &CStr =
    c"SELECT application_id, user_version FROM pragma_application_id, pragma_user_version";
/// Sets the seed of a new world.
pub const SET_SEED: &CStr = c"INSERT INTO metadata(id,seed) VALUES(1,?)";
/// Reads the seed.
pub const SEED: &CStr = c"SELECT seed FROM metadata WHERE id=1";
/// Reads the stored chunk at x and z.
pub const CHUNK: &CStr = c"SELECT data FROM chunks WHERE x=? AND z=?";
/// Stores the chunk at x and z.
pub const SAVE_CHUNK: &CStr =
    c"INSERT INTO chunks(x,z,data) VALUES(?,?,?) ON CONFLICT(x,z) DO UPDATE SET data=excluded.data";
/// Stores a generated chunk at x and z, unless it was stored already.
pub const ADD_CHUNK: &CStr = c"INSERT OR IGNORE INTO chunks(x,z,data) VALUES(?,?,?)";
/// Reads the host player.
pub const PLAYER: &CStr = c"SELECT data FROM game_state WHERE id=1";
/// Stores the host player.
pub const SAVE_PLAYER: &CStr =
    c"INSERT INTO game_state(id,data) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data";
/// Reads a guest by name.
pub const GUEST: &CStr = c"SELECT data FROM players WHERE name=?";
/// Stores a guest by name.
pub const SAVE_GUEST: &CStr = c"INSERT INTO players(name,data) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET data=excluded.data";
/// Reads the blocks whose fluid still flows.
pub const FLUIDS: &CStr = c"SELECT x,y,z FROM fluid_updates";
/// Forgets the flowing fluid before it's stored again.
pub const CLEAR_FLUIDS: &CStr = c"DELETE FROM fluid_updates";
/// Stores a block whose fluid still flows.
pub const ADD_FLUID: &CStr = c"INSERT OR IGNORE INTO fluid_updates(x,y,z) VALUES(?,?,?)";

/// Checks a world name, which is also its file name, and returns it trimmed.
///
/// # Errors
///
/// When the name is empty, too long, or no safe file name.
pub fn validate_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        Err("Enter a name for the world".into())
    } else if name.chars().count() > MAX_NAME_LENGTH {
        Err(format!("Use at most {MAX_NAME_LENGTH} characters"))
    } else if name.starts_with('.') || name.ends_with('.') || !name.chars().all(valid_char) {
        Err("Names can't contain < > : \" / \\ | ? * or start or end with a dot".into())
    } else {
        Ok(name)
    }
}

// MARK: SQLite
/// A SQLite connection, statements borrow it.
pub struct Connection {
    raw: *mut sql::sqlite3,
    error_prefix: &'static str,
}

impl Connection {
    /// Opens the database at the path read-write without a mutex, with extra open flags
    /// like [`SQLITE_OPEN_CREATE`]. Error messages start with the error prefix.
    pub fn open(path: &CStr, flags: c_int, error_prefix: &'static str) -> Result<Self, String> {
        let mut raw = ptr::null_mut();
        // SAFETY: The path is a C string, SQLite writes the connection to raw.
        let code = unsafe {
            sql::sqlite3_open_v2(
                path.as_ptr(),
                &mut raw,
                sql::SQLITE_OPEN_READWRITE | sql::SQLITE_OPEN_NOMUTEX | flags,
                ptr::null(),
            )
        };
        if raw.is_null() {
            return Err(format!(
                "{error_prefix}SQLite could not allocate a connection"
            ));
        }
        let db = Self { raw, error_prefix };
        db.check(code)?;
        Ok(db)
    }

    /// The raw connection, for the SQLite calls this wrapper has no method for.
    pub const fn as_ptr(&self) -> *mut sql::sqlite3 {
        self.raw
    }

    /// The last error of the connection.
    pub fn error(&self) -> String {
        // SAFETY: The connection is open, SQLite returns a C string it owns until the next call.
        let message = unsafe { CStr::from_ptr(sql::sqlite3_errmsg(self.raw)) };
        format!("{}{}", self.error_prefix, message.to_string_lossy())
    }

    /// The last error of the connection when the result code isn't `SQLITE_OK`.
    pub fn check(&self, code: c_int) -> Result<(), String> {
        if code == sql::SQLITE_OK {
            Ok(())
        } else {
            Err(self.error())
        }
    }

    /// Runs the statements of the query.
    pub fn exec(&self, query: &CStr) -> Result<(), String> {
        // SAFETY: The connection is open and the query is a C string.
        self.check(unsafe {
            sql::sqlite3_exec(
                self.raw,
                query.as_ptr(),
                None,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })
    }

    /// Runs the writes in one transaction, which is rolled back when they fail.
    pub fn transaction<T>(&self, writes: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.exec(c"BEGIN IMMEDIATE")?;
        let result = writes().and_then(|value| self.exec(c"COMMIT").map(|()| value));
        if result.is_err() {
            let _ = self.exec(c"ROLLBACK");
        }
        result
    }

    /// Prepares the first statement of the query.
    pub fn prepare(&self, query: &CStr) -> Result<Statement<'_>, String> {
        let mut raw = ptr::null_mut();
        // SAFETY: The connection is open and the query is a C string, SQLite writes the
        // statement to raw, which stays null when it fails.
        self.check(unsafe {
            sql::sqlite3_prepare_v2(self.raw, query.as_ptr(), -1, &mut raw, ptr::null_mut())
        })?;
        // SQLite succeeds without a statement for empty or comment-only SQL.
        if raw.is_null() {
            return Err(format!("{}Empty SQLite statement", self.error_prefix));
        }
        Ok(Statement { raw, db: self })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: The statements borrow the connection, so they are finalized already.
        unsafe {
            sql::sqlite3_close(self.raw);
        }
    }
}

/// A prepared statement of a [`Connection`].
pub struct Statement<'a> {
    raw: *mut sql::sqlite3_stmt,
    db: &'a Connection,
}

impl Statement<'_> {
    /// The raw statement, for the SQLite calls this wrapper has no method for.
    pub const fn as_ptr(&self) -> *mut sql::sqlite3_stmt {
        self.raw
    }

    /// Binds an integer parameter, counted from 1.
    pub fn bind_int(&mut self, index: c_int, value: i64) -> Result<(), String> {
        // SAFETY: The statement is prepared and exclusively borrowed.
        self.db
            .check(unsafe { sql::sqlite3_bind_int64(self.raw, index, value) })
    }

    /// Binds a blob parameter, counted from 1, SQLite copies the data.
    pub fn bind_blob(&mut self, index: c_int, data: &[u8]) -> Result<(), String> {
        let length = c_int::try_from(data.len()).map_err(|e| e.to_string())?;
        // SAFETY: The statement is prepared and SQLite copies the data with SQLITE_TRANSIENT.
        self.db.check(unsafe {
            sql::sqlite3_bind_blob(
                self.raw,
                index,
                data.as_ptr().cast(),
                length,
                sql::SQLITE_TRANSIENT(),
            )
        })
    }

    /// Steps to the next row, `false` when there is none.
    pub fn row(&mut self) -> Result<bool, String> {
        // SAFETY: The statement is prepared and exclusively borrowed while it steps.
        match unsafe { sql::sqlite3_step(self.raw) } {
            sql::SQLITE_ROW => Ok(true),
            sql::SQLITE_DONE => Ok(false),
            _ => Err(self.db.error()),
        }
    }

    /// Runs a statement without rows and makes it ready to run again with new bindings.
    pub fn done(&mut self) -> Result<(), String> {
        let row = self.row();
        // SAFETY: The statement is prepared and exclusively borrowed.
        unsafe { sql::sqlite3_reset(self.raw) };
        if row? {
            Err("Unexpected SQLite row".into())
        } else {
            Ok(())
        }
    }

    /// The integer of a column of the current row.
    pub fn integer(&self, column: c_int) -> i64 {
        // SAFETY: The statement is prepared, SQLite returns 0 when it isn't on a row.
        unsafe { sql::sqlite3_column_int64(self.raw, column) }
    }

    /// The saved blob of a column of the current row, valid until the statement steps again.
    pub fn blob(&mut self, column: c_int) -> Result<&[u8], String> {
        // SAFETY: The statement is live. Request the blob before measuring its byte length.
        let (data, size) = unsafe {
            (
                sql::sqlite3_column_blob(self.raw, column),
                sql::sqlite3_column_bytes(self.raw, column),
            )
        };
        if data.is_null() || !(1..=MAX_BLOB_SIZE as c_int).contains(&size) {
            return Err("Invalid saved data".into());
        }
        // SAFETY: The exclusive borrow prevents stepping or converting the column again.
        Ok(unsafe { std::slice::from_raw_parts(data.cast(), size as usize) })
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        // SAFETY: The statement is owned and finalized exactly once.
        unsafe {
            sql::sqlite3_finalize(self.raw);
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_requires_a_statement() {
        let db = Connection::open(c":memory:", SQLITE_OPEN_CREATE, "").unwrap();
        assert!(db.prepare(c"").is_err());
        assert!(db.prepare(c"-- comment").is_err());
        let mut statement = db.prepare(c"SELECT x'00ff'").unwrap();
        assert!(statement.row().unwrap());
        assert_eq!(statement.blob(0).unwrap(), &[0, 255]);
    }

    #[test]
    fn names_are_trimmed_and_safe_file_names() {
        assert_eq!(validate_name("  Hello World "), Ok("Hello World"));
        for name in ["", "   ", ".hidden", "end.", "a/b", "a\\b", "what?", "a\tb"] {
            assert!(validate_name(name).is_err(), "{name}");
        }
        assert!(validate_name(&"x".repeat(MAX_NAME_LENGTH)).is_ok());
        assert!(validate_name(&"x".repeat(MAX_NAME_LENGTH + 1)).is_err());
        assert_eq!(validate_name("x").map(ToString::to_string), Ok("x".into()));
    }

    #[test]
    fn schema_sets_the_identity() {
        let schema = SCHEMA.to_str().unwrap();
        assert!(schema.contains(&format!("application_id={APPLICATION_ID};")));
        assert!(schema.contains(&format!("user_version={VERSION};")));
    }
}

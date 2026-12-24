/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Opening the database, and changing synced rows with the revision counter.

use std::path::Path;
use std::thread;

use anyhow::Result;
use bsql::{Bind, Connection, FromRow, Migration, PoolOptions, SqliteMode, Statement, Value};
use jiff::Timestamp;
use uuid::Uuid;

use crate::models::{Album, Artist, Track};

// MARK: Opening
/// The tables of the library. An app that has more tables adds them to the same migration.
pub const TABLES: &str = include_str!("tables.sql");

/// Open the database at the path, it is created with the tables when needed
pub fn open(path: impl AsRef<Path>, tables: &'static str) -> Result<Connection> {
    log::info!("Using database at {}", path.as_ref().display());
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let database = Connection::open_sqlite(
        path,
        SqliteMode::ReadWrite,
        PoolOptions {
            // One of them is the writer, so there are also readers on a single core
            max_connections: threads.max(4),
        },
    )?;
    database.enable_wal_logging()?;
    migrate(&database, tables)?;
    Ok(database)
}

/// Open an empty in memory database
pub fn open_memory(tables: &'static str) -> Result<Connection> {
    let database = Connection::open_sqlite_memory()?;
    migrate(&database, tables)?;
    Ok(database)
}

fn migrate(database: &Connection, tables: &'static str) -> Result<()> {
    // The writer waits for the scan and backup commands of other processes
    database.execute_script("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 30000")?;
    log::info!("Running database migrations...");
    database.migration(&[
        Migration {
            name: "v1__create_tables",
            sql: tables,
        },
        Migration {
            name: "v2__artist_images",
            sql: "ALTER TABLE artists ADD COLUMN image_id TEXT;
                ALTER TABLE artists ADD COLUMN image_checked_at INTEGER;",
        },
        Migration {
            name: "v3__catalog_tracks",
            sql: "ALTER TABLE tracks ADD COLUMN catalog INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE artists ADD COLUMN catalog_checked_at INTEGER;",
        },
        Migration {
            name: "v4__import_queue",
            sql: include_str!("import_queue.sql"),
        },
    ])?;
    // The queue goes with its user, in the apps that have users
    if database.query_some::<bool>(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'users')",
        (),
    )? {
        database.execute_script(
            "CREATE TRIGGER IF NOT EXISTS users_delete_import_queue AFTER DELETE ON users BEGIN
                DELETE FROM import_queue WHERE user_id = old.id;
            END",
        )?;
    }
    // A database that existed before the id gets one now
    database.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('database_id', ?)",
        Uuid::now_v7().to_string(),
    )?;
    Ok(())
}

/// The random id of the database, so clients notice when it is replaced by a backup
pub fn database_id(db: &Connection) -> Result<String> {
    Ok(db.query_some::<String>("SELECT value FROM settings WHERE key = 'database_id'", ())?)
}

/// Write a consistent copy of a database, also while a server is using it. The copy gets its own
/// database id, so the clients of a server that is restored from it get everything again.
pub fn backup(database: impl AsRef<Path>, path: &str) -> Result<()> {
    let database = Connection::open_sqlite(
        database,
        SqliteMode::ReadOnly,
        PoolOptions::single_connection(),
    )?;
    database.execute_script(&format!(
        "PRAGMA busy_timeout = 30000; VACUUM INTO '{}'",
        path.replace('\'', "''")
    ))?;
    let copy = Connection::open_sqlite(
        path,
        SqliteMode::ReadWrite,
        PoolOptions::single_connection(),
    )?;
    copy.execute(
        "UPDATE settings SET value = ? WHERE key = 'database_id'",
        Uuid::now_v7().to_string(),
    )?;
    Ok(())
}

// MARK: Revisions
/// The revision counter inside a transaction
pub struct Revisions {
    current: i64,
    /// Time of the changes
    pub now: Timestamp,
}

impl Revisions {
    /// The revision for the next changed row
    #[allow(clippy::should_implement_trait)]
    pub const fn next(&mut self) -> i64 {
        self.current += 1;
        self.current
    }

    /// The revision of the last change
    pub const fn current(&self) -> i64 {
        self.current
    }
}

/// Read in a transaction that sees one snapshot and does not wait for the writer, with the
/// revision of the last change in it
pub fn read<T>(
    database: &Connection,
    operation: impl FnOnce(&Connection, i64) -> Result<T>,
) -> Result<T> {
    database.read_transaction(|db| {
        let current = db
            .query_some::<String>("SELECT value FROM settings WHERE key = 'revision'", ())?
            .parse()?;
        operation(db, current)
    })
}

/// Where the changes for a client start: after its cursor, or at the start when it has the changes
/// of another database or is ahead of this one, which both happen after a restored backup
pub fn sync_start(
    db: &Connection,
    cursor: i64,
    current: i64,
    client_database_id: Option<&str>,
) -> Result<i64> {
    let is_other = match client_database_id {
        Some(id) => id != database_id(db)?,
        None => false,
    };
    Ok(if is_other || cursor > current {
        0
    } else {
        cursor
    })
}

/// Change synced rows in a transaction. The counter is saved in the same transaction and there is
/// only one writer, so clients never see a revision before the lower ones.
pub fn change<T>(
    database: &Connection,
    operation: impl FnOnce(&Connection, &mut Revisions) -> Result<T>,
) -> Result<T> {
    database.transaction(|db| {
        let current = db
            .query_some::<String>("SELECT value FROM settings WHERE key = 'revision'", ())?
            .parse()?;
        let mut revisions = Revisions {
            current,
            now: Timestamp::now(),
        };
        let result = operation(db, &mut revisions)?;
        if revisions.current != current {
            db.execute(
                "UPDATE settings SET value = ? WHERE key = 'revision'",
                revisions.current.to_string(),
            )?;
        }
        Ok(result)
    })
}

// MARK: SyncedRow
/// A row with a revision
pub trait SyncedRow: Bind + Clone + FromRow + PartialEq {
    /// Name of the table
    const TABLE: &'static str;
    /// The columns, separated by commas
    const COLUMNS: &'static str;
    /// The placeholders of the columns
    const VALUES: &'static str;

    /// The id
    fn id(&self) -> Uuid;

    /// Take over the revision and times of the row that this one replaces
    fn keep_times(&mut self, old: &Self);

    /// Set the revision and time of a change
    fn set_changed(&mut self, revision: i64, now: Timestamp);

    /// Whether clients have to know about the changes since the old row
    fn needs_sync(&self, old: &Self) -> bool {
        self != old
    }
}

macro_rules! impl_synced_row {
    ($type:ty, $table:literal $(, $needs_sync:item)?) => {
        impl SyncedRow for $type {
            const TABLE: &'static str = $table;
            const COLUMNS: &'static str = Self::columns();
            const VALUES: &'static str = Self::values();

            fn id(&self) -> Uuid {
                self.id
            }

            fn keep_times(&mut self, old: &Self) {
                self.revision = old.revision;
                self.created_at = old.created_at;
                self.updated_at = old.updated_at;
            }

            fn set_changed(&mut self, revision: i64, now: Timestamp) {
                self.revision = revision;
                self.updated_at = now;
            }

            $($needs_sync)?
        }
    };
}

impl_synced_row!(Artist, "artists");
impl_synced_row!(Album, "albums");
impl_synced_row!(
    Track,
    "tracks",
    // Clients do not know the path and modified time
    fn needs_sync(&self, old: &Self) -> bool {
        Self {
            path: self.path.clone(),
            modified_at: self.modified_at,
            ..old.clone()
        } != *self
    }
);

/// Find a synced row by id
pub fn find<T: SyncedRow>(db: &Connection, id: Uuid) -> Result<Option<T>> {
    find_by(db, "id", id)
}

/// Find a synced row by a unique column
pub fn find_by<T: SyncedRow>(
    db: &Connection,
    column: &str,
    value: impl Into<Value>,
) -> Result<Option<T>> {
    Ok(db.query_first(
        format!(
            "SELECT {} FROM {} WHERE {column} = ? LIMIT 1",
            T::COLUMNS,
            T::TABLE
        ),
        value.into(),
    )?)
}

/// Insert or update a synced row with a new revision, unless nothing changed. `changed` is set when
/// something else changed that is synced with the row, like its artists.
pub fn save<T: SyncedRow>(
    db: &Connection,
    revisions: &mut Revisions,
    mut row: T,
    changed: bool,
) -> Result<()> {
    let old = find::<T>(db, row.id())?;
    if let Some(old) = &old {
        row.keep_times(old);
        if !changed && row == *old {
            return Ok(());
        }
    }
    if changed || old.is_none_or(|old| row.needs_sync(&old)) {
        row.set_changed(revisions.next(), revisions.now);
    }
    let updates = T::COLUMNS
        .split(", ")
        .filter(|column| *column != "id")
        .map(|column| format!("{column} = excluded.{column}"))
        .collect::<Vec<_>>()
        .join(", ");
    db.execute(
        format!(
            "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT (id) DO UPDATE SET {updates}",
            T::TABLE,
            T::COLUMNS,
            T::VALUES
        ),
        row,
    )?;
    Ok(())
}

// MARK: Query helpers
/// All the rows of a query. The statement is closed after it, as it would block the next query on
/// a database with one connection.
pub fn all<T: FromRow>(
    db: &Connection,
    query: impl AsRef<str>,
    params: impl Bind,
) -> Result<Vec<T>> {
    Ok(db.query::<T>(query, params)?.collect::<Result<_, _>>()?)
}

/// All the rows of a query with a list of parameters
pub(crate) fn all_with<T: FromRow>(
    db: &Connection,
    query: &str,
    params: &[Value],
) -> Result<Vec<T>> {
    let mut statement: Statement<T> = db.prepare(query)?;
    for (index, value) in (0..).zip(params) {
        statement.bind_value(index, value.clone())?;
    }
    Ok(statement.collect::<Result<_, _>>()?)
}

/// An id as SQL literal, to use it in lists
pub(crate) fn id_literal(id: Uuid) -> String {
    let hex = id
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("x'{hex}'")
}

/// Ids as the values of an SQL `IN` list
pub fn id_literals(ids: impl IntoIterator<Item = Uuid>) -> String {
    ids.into_iter()
        .map(id_literal)
        .collect::<Vec<_>>()
        .join(", ")
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Artist;

    fn revision(db: &Connection) -> String {
        db.query_some("SELECT value FROM settings WHERE key = 'revision'", ())
            .unwrap()
    }

    #[test]
    fn test_only_changes_get_a_revision() {
        let db = open_memory(TABLES).unwrap();
        let artist = Artist {
            name: "Artist".to_string(),
            ..Default::default()
        };
        let save = |artist: &Artist, changed| {
            change(&db, |db, revisions| {
                save(db, revisions, artist.clone(), changed)
            })
            .unwrap();
            find::<Artist>(&db, artist.id).unwrap().unwrap().revision
        };
        assert_eq!(save(&artist, false), 1);
        assert_eq!(save(&artist, false), 1);
        assert_eq!(save(&artist, true), 2);
        let renamed = Artist {
            name: "Other".to_string(),
            ..artist
        };
        assert_eq!(save(&renamed, false), 3);
        assert_eq!(revision(&db), "3");
    }

    #[test]
    fn test_failed_change_keeps_the_revision() {
        let db = open_memory(TABLES).unwrap();
        let result = change(&db, |db, revisions| -> Result<()> {
            save(db, revisions, Artist::default(), false)?;
            anyhow::bail!("failed")
        });
        assert!(result.is_err());
        assert_eq!(revision(&db), "0");
        assert_eq!(
            db.query_some::<i64>("SELECT COUNT(*) FROM artists", ())
                .unwrap(),
            0
        );
    }

    #[test]
    fn test_backup_of_open_database() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("database.db");
        let db = open(&path, TABLES).unwrap();
        change(&db, |db, revisions| {
            save(db, revisions, Artist::default(), false)
        })
        .unwrap();
        let copy = folder.path().join("it's a copy.db");
        backup(&path, copy.to_str().unwrap()).unwrap();
        let restored = open(&copy, TABLES).unwrap();
        assert_eq!(revision(&restored), "1");
        // Clients see that it is another database
        let id = database_id(&db).unwrap();
        assert_ne!(database_id(&restored).unwrap(), id);
        assert_eq!(sync_start(&db, 1, 1, Some(&id)).unwrap(), 1);
        assert_eq!(sync_start(&restored, 1, 1, Some(&id)).unwrap(), 0);
        assert_eq!(sync_start(&restored, 1, 1, None).unwrap(), 1);
        assert_eq!(sync_start(&restored, 2, 1, None).unwrap(), 0);
        // An existing file is not overwritten
        assert!(backup(&path, copy.to_str().unwrap()).is_err());
    }
}

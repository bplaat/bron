/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

use std::sync::atomic::Ordering;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use super::*;
use crate::Value;

#[test]
fn pool_options_defaults() {
    let workers = std::thread::available_parallelism().map_or(1, |count| count.get());
    assert_eq!(PoolOptions::default().max_connections, workers);
    assert_eq!(PoolOptions::single_connection().max_connections, 1);
}

#[test]
fn zero_connection_pool_is_rejected() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let error = Connection::open_sqlite(
        dir.path().join("zero-pool.db"),
        crate::sqlite::SqliteMode::ReadWrite,
        PoolOptions { max_connections: 0 },
    )
    .err()
    .expect("zero-sized pool should fail");
    assert!(error.to_string().contains("greater than zero"));
}

#[test]
fn poisoned_lease_lock_is_recovered_before_reuse() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    let lease = database.sqlite_pool()?.acquire_writer()?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _connection = lease.connection();
        panic!("poison lease lock");
    }));
    assert!(result.is_err());
    drop(lease.connection());
    assert!(!lease.healthy.load(Ordering::Acquire));
    drop(lease);
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    Ok(())
}

#[test]
fn query_binds_a_list_of_values() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute(
        "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT) STRICT",
        (),
    )?;
    database.execute(
        "INSERT INTO items VALUES (?, ?), (?, ?)",
        vec![
            Value::from(1_i64),
            Value::from("a".to_owned()),
            Value::from(2_i64),
            Value::from("b".to_owned()),
        ],
    )?;
    let params = [Value::from(1_i64), Value::from("b".to_owned())];
    assert_eq!(
        database.query_some::<i64>(
            "SELECT COUNT(id) FROM items WHERE id = ? OR name = ?",
            params.as_slice()
        )?,
        2
    );
    Ok(())
}

#[test]
fn query_first_reads_an_optional_row() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    database.execute("INSERT INTO items VALUES (1)", ())?;
    assert_eq!(
        database.query_first::<i64>("SELECT id FROM items WHERE id = ?", 1_i64)?,
        Some(1)
    );
    assert_eq!(
        database.query_first::<i64>("SELECT id FROM items WHERE id = ?", 2_i64)?,
        None
    );
    Ok(())
}

#[test]
fn sqlite_memory_uses_one_serialized_connection() -> Result<(), StatementError> {
    let error = Connection::open_sqlite(
        ":memory:",
        crate::sqlite::SqliteMode::ReadWrite,
        PoolOptions { max_connections: 2 },
    )
    .err()
    .expect("multi-connection in-memory database should fail");
    assert!(error.to_string().contains("exactly one connection"));

    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    database.execute("INSERT INTO items VALUES (1), (2)", ())?;
    let pool = database.sqlite_pool()?;
    assert_eq!(pool.max_connections, 1);
    assert_eq!(pool.state.lock().expect("pool lock").reader_total, 0);
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        2
    );
    Ok(())
}

#[test]
fn read_transaction_sees_one_snapshot_and_does_not_block_the_writer() -> Result<(), Box<dyn Error>>
{
    let dir = tempfile::tempdir()?;
    let database = Connection::open_sqlite(
        dir.path().join("snapshot.db"),
        crate::sqlite::SqliteMode::ReadWrite,
        PoolOptions { max_connections: 4 },
    )?;
    database.enable_wal_logging()?;
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    database.execute("INSERT INTO items VALUES (1)", ())?;
    let count = |db: &Connection| db.query_some::<i64>("SELECT COUNT(*) FROM items", ());
    database.read_transaction(|db| -> Result<(), Box<dyn Error>> {
        assert_eq!(count(db)?, 1);
        // The writer commits while the snapshot is open
        let writer = database.clone();
        std::thread::spawn(move || {
            writer.transaction(|db| db.execute("INSERT INTO items VALUES (2)", ()).map(drop))
        })
        .join()
        .expect("writer thread")?;
        assert_eq!(count(db)?, 1);
        Ok(())
    })?;
    assert_eq!(count(&database)?, 2);

    // Without readers it uses the writer
    let memory = Connection::open_sqlite_memory()?;
    memory.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    assert_eq!(memory.read_transaction(|db| count(db))?, 0);
    Ok(())
}

#[test]
fn sqlite_single_connection_uses_one_read_write_handle() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("single-connection.db");
    let database = Connection::open_sqlite(
        &path,
        crate::sqlite::SqliteMode::ReadWrite,
        PoolOptions::single_connection(),
    )?;
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    database.execute("INSERT INTO items VALUES (1)", ())?;
    assert_eq!(database.query_some::<i64>("SELECT id FROM items", ())?, 1);

    let state = database.sqlite_pool()?.state.lock().expect("pool lock");
    assert!(state.writer.is_some());
    assert_eq!(state.reader_total, 0);
    Ok(())
}

#[test]
fn execution_result_belongs_to_the_operation() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let result = database.execute("INSERT INTO items VALUES (10), (11)", ())?;
    assert_eq!(result.affected_rows, 2);
    assert_eq!(result.last_insert_row_id, 11);
    Ok(())
}

#[test]
fn pooled_transaction_control_is_rejected_and_rolled_back() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    assert!(database.execute("BEGIN", ()).is_err());
    assert!(
        database
            .execute_script("BEGIN; INSERT INTO items VALUES (1)")
            .is_err()
    );
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        0
    );
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn escaped_transaction_connection_is_invalidated() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let escaped = Arc::new(Mutex::new(None));
    let output = Arc::clone(&escaped);
    let error = database
        .transaction(|transaction| -> Result<(), StatementError> {
            *output.lock().expect("escaped lock") = Some(transaction.clone());
            Ok(())
        })
        .expect_err("escaping a transaction must fail");
    assert!(error.to_string().contains("must not escape"));
    let escaped = escaped
        .lock()
        .expect("escaped lock")
        .take()
        .expect("escaped connection");
    assert!(escaped.execute("INSERT INTO items VALUES (1)", ()).is_err());
    drop(escaped);
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn escaped_transaction_connection_is_invalidated_after_error() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let escaped = Arc::new(Mutex::new(None));
    let output = Arc::clone(&escaped);
    let error = database
        .transaction(|transaction| -> Result<(), StatementError> {
            *output.lock().expect("escaped lock") = Some(transaction.clone());
            Err(StatementError::new("abort"))
        })
        .expect_err("transaction should fail");
    assert!(error.to_string().contains("abort"));
    let escaped = escaped
        .lock()
        .expect("escaped lock")
        .take()
        .expect("escaped connection");
    assert!(escaped.execute("INSERT INTO items VALUES (1)", ()).is_err());
    drop(escaped);
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn escaped_transaction_statement_is_rejected() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let error = database
        .transaction(|transaction| transaction.prepare::<()>("INSERT INTO items VALUES (1)"))
        .err()
        .expect("escaping a transaction statement must fail");
    assert!(error.to_string().contains("must not escape"));
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn transaction_error_rolls_back_and_rejects_nesting() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let error = database
        .transaction(|transaction| -> Result<(), StatementError> {
            transaction.execute("INSERT INTO items VALUES (1)", ())?;
            assert!(
                transaction
                    .transaction(|_| -> Result<(), StatementError> { Ok(()) })
                    .is_err()
            );
            Err(StatementError::new("abort"))
        })
        .expect_err("closure error must propagate");
    assert!(error.to_string().contains("abort"));
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        0
    );
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn failed_script_rolls_back_its_transaction() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let script =
        "BEGIN TRANSACTION; INSERT INTO items VALUES (1); INSERT INTO missing VALUES (1); COMMIT;";
    let error = database
        .execute_script(script)
        .expect_err("missing table must fail");
    assert!(error.to_string().contains("missing"));
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        0
    );
    database.execute_script("BEGIN TRANSACTION; INSERT INTO items VALUES (2); COMMIT;")?;
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        1
    );
    Ok(())
}

#[test]
fn read_only_pool_can_execute_read_only_scripts() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("read-only.db");
    {
        let database = Connection::open_sqlite(
            &path,
            crate::sqlite::SqliteMode::ReadWrite,
            PoolOptions::default(),
        )?;
        database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    }
    {
        let database = Connection::open_sqlite(
            &path,
            crate::sqlite::SqliteMode::ReadOnly,
            PoolOptions { max_connections: 2 },
        )?;
        database.execute_script("SELECT * FROM items")?;
    }
    Ok(())
}

#[test]
fn transaction_panic_rolls_back_and_releases_writer() -> Result<(), StatementError> {
    let database = Connection::open_sqlite_memory().expect("open SQLite");
    database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY) STRICT", ())?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = database.transaction(|transaction| -> Result<(), StatementError> {
            transaction.execute("INSERT INTO items VALUES (1)", ())?;
            panic!("abort transaction");
        });
    }));
    assert!(result.is_err());
    assert_eq!(
        database.query_some::<i64>("SELECT COUNT(*) FROM items", ())?,
        0
    );
    database.execute("INSERT INTO items VALUES (2)", ())?;
    Ok(())
}

#[test]
fn sqlite_transactions_serialize_writers() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pool.db");
    let database = Connection::open_sqlite(
        &path,
        crate::sqlite::SqliteMode::ReadWrite,
        PoolOptions { max_connections: 3 },
    )?;
    database.enable_wal_logging()?;
    database.transaction(|writer| -> Result<(), StatementError> {
        assert_eq!(writer.query_some::<i64>("PRAGMA synchronous", ())?, 1);
        Ok(())
    })?;
    database.execute("CREATE TABLE items (value INTEGER NOT NULL) STRICT", ())?;
    database.execute("INSERT INTO items VALUES (0)", ())?;

    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let first = database.clone();
    let first_writer = std::thread::Builder::new()
        .name("test-first-writer".to_string())
        .spawn(move || {
            first.transaction(|transaction| -> Result<(), StatementError> {
                transaction.execute("UPDATE items SET value = 1", ())?;
                started_tx.send(()).expect("signal transaction start");
                release_rx.recv().expect("release transaction");
                Ok(())
            })
        })
        .expect("spawn first writer");
    started_rx.recv_timeout(Duration::from_secs(1))?;

    let (attempting_tx, attempting_rx) = mpsc::channel();
    let (finished_tx, finished_rx) = mpsc::channel();
    let second = database.clone();
    let second_writer = std::thread::Builder::new()
        .name("test-second-writer".to_string())
        .spawn(move || {
            attempting_tx.send(()).expect("signal writer attempt");
            let result = second.execute("UPDATE items SET value = 2", ());
            finished_tx.send(result).expect("signal writer completion");
        })
        .expect("spawn second writer");
    attempting_rx.recv_timeout(Duration::from_secs(1))?;
    assert!(finished_rx.recv_timeout(Duration::from_millis(50)).is_err());
    assert_eq!(
        database.query_some::<i64>("SELECT value FROM items", ())?,
        0
    );

    release_tx.send(())?;
    first_writer.join().expect("first writer")?;
    finished_rx.recv_timeout(Duration::from_secs(1))??;
    second_writer.join().expect("second writer");
    assert_eq!(
        database.query_some::<i64>("SELECT value FROM items", ())?,
        2
    );
    Ok(())
}

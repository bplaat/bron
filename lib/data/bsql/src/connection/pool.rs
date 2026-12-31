/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(feature = "mysql")]
use std::time::{Duration, Instant};

use super::*;

pub(crate) struct ConnectionLease {
    connection: Option<Mutex<InnerConnection>>,
    return_to: Option<LeaseReturn>,
    pub(super) healthy: AtomicBool,
    finished: AtomicBool,
}

impl ConnectionLease {
    fn new(connection: InnerConnection, return_to: LeaseReturn) -> Arc<Self> {
        Arc::new(Self {
            connection: Some(Mutex::new(connection)),
            return_to: Some(return_to),
            healthy: AtomicBool::new(true),
            finished: AtomicBool::new(false),
        })
    }

    pub(crate) fn connection(&self) -> std::sync::MutexGuard<'_, InnerConnection> {
        let connection = self
            .connection
            .as_ref()
            .expect("lease connection is present");
        match connection.lock() {
            Ok(connection) => connection,
            Err(error) => {
                self.mark_broken();
                error.into_inner()
            }
        }
    }

    pub(crate) fn active_connection(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, InnerConnection>, StatementError> {
        let connection = self.connection();
        self.ensure_active()?;
        Ok(connection)
    }

    pub(crate) fn ensure_active(&self) -> Result<(), StatementError> {
        if self.finished.load(Ordering::Acquire) {
            return Err(StatementError::new(
                "transaction connection is no longer active",
            ));
        }
        Ok(())
    }

    pub(crate) fn mark_broken(&self) {
        self.healthy.store(false, Ordering::Release);
    }

    pub(super) fn begin_transaction(&self, read_only: bool) -> Result<(), StatementError> {
        let result = self.connection().begin(read_only);
        if let Err(error) = &result
            && error.connection_broken
        {
            self.mark_broken();
        }
        result
    }

    pub(super) fn finish_transaction(&self, commit: bool) -> Result<(), StatementError> {
        self.finished.store(true, Ordering::Release);
        let result = self.connection().finish(commit);
        if let Err(error) = &result
            && error.connection_broken
        {
            self.mark_broken();
        }
        result
    }
}

impl Drop for ConnectionLease {
    fn drop(&mut self) {
        let (Some(connection), Some(return_to)) = (self.connection.take(), self.return_to.take())
        else {
            return;
        };
        let (connection, lock_healthy) = match connection.into_inner() {
            Ok(connection) => (connection, true),
            Err(error) => (error.into_inner(), false),
        };
        return_to.release(
            connection,
            lock_healthy && self.healthy.load(Ordering::Acquire),
        );
    }
}

pub(super) enum LeaseReturn {
    #[cfg(feature = "mysql")]
    Mysql(Arc<MysqlPool>),
    #[cfg(feature = "sqlite")]
    SqliteReader(Arc<SqlitePool>),
    #[cfg(feature = "sqlite")]
    SqliteWriter(Arc<SqlitePool>),
}

impl LeaseReturn {
    fn release(self, connection: InnerConnection, healthy: bool) {
        #[cfg(not(feature = "mysql"))]
        let _ = healthy;
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(pool) => {
                if healthy {
                    pool.put_back(connection);
                } else {
                    pool.discard(connection);
                }
            }
            #[cfg(feature = "sqlite")]
            Self::SqliteReader(pool) => pool.put_back_reader(connection),
            #[cfg(feature = "sqlite")]
            Self::SqliteWriter(pool) => pool.put_back_writer(connection),
        }
    }
}

#[derive(Clone)]
pub(super) enum ConnectionPool {
    #[cfg(feature = "mysql")]
    Mysql(Arc<MysqlPool>),
    #[cfg(feature = "sqlite")]
    Sqlite(Arc<SqlitePool>),
}

impl ConnectionPool {
    pub(super) fn prepare<T: FromRow>(&self, query: &str) -> Result<Statement<T>, StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(pool) => prepare_on_lease(pool.acquire()?, query),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) => pool.prepare(query),
        }
    }

    pub(super) fn acquire_writer(&self) -> Result<Arc<ConnectionLease>, StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(pool) => pool.acquire(),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) => pool.acquire_writer(),
        }
    }

    /// A connection for a read-only transaction, which does not wait for the writer when the pool
    /// has readers
    pub(super) fn acquire_snapshot_reader(&self) -> Result<Arc<ConnectionLease>, StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(pool) => pool.acquire(),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) if pool.is_read_only() || pool.max_connections > 1 => {
                pool.acquire_reader()
            }
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) => pool.acquire_writer(),
        }
    }

    pub(super) fn acquire_script_connection(&self) -> Result<Arc<ConnectionLease>, StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(pool) => pool.acquire(),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) if pool.is_read_only() => pool.acquire_reader(),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(pool) => pool.acquire_writer(),
        }
    }
}

pub(super) fn prepare_on_lease<T: FromRow>(
    lease: Arc<ConnectionLease>,
    query: &str,
) -> Result<Statement<T>, StatementError> {
    let mut connection = lease.active_connection()?;
    let result = match &mut *connection {
        #[cfg(feature = "mysql")]
        InnerConnection::Mysql(client) => client
            .prepare(query)
            .map(|prepared| Statement::new_mysql(prepared, Arc::clone(&lease))),
        #[cfg(feature = "sqlite")]
        InnerConnection::Sqlite(connection) => connection
            .prepare(query)
            .map(|prepared| Statement::new_sqlite(prepared, Arc::clone(&lease))),
    };
    drop(connection);
    if let Err(error) = &result
        && error.connection_broken
    {
        lease.mark_broken();
    }
    result
}

/// Idle MySQL connections are pinged before reuse after this long
#[cfg(feature = "mysql")]
const MYSQL_PING_AFTER_IDLE: Duration = Duration::from_secs(1);

#[cfg(feature = "mysql")]
pub(super) struct MysqlPool {
    state: Mutex<MysqlState>,
    available: Condvar,
    options: crate::mysql::MysqlOptions,
    max_connections: usize,
}

#[cfg(feature = "mysql")]
pub(super) struct MysqlState {
    idle: Vec<(InnerConnection, Instant)>,
    total: usize,
}

#[cfg(feature = "mysql")]
impl MysqlPool {
    pub(super) fn new(
        options: crate::mysql::MysqlOptions,
        pool: PoolOptions,
    ) -> Result<Arc<Self>, ConnectionError> {
        validate_pool_options(&pool)?;
        let client = crate::mysql::Client::connect(&options).map_err(ConnectionError::new)?;
        Ok(Arc::new(Self {
            state: Mutex::new(MysqlState {
                idle: vec![(InnerConnection::Mysql(client), Instant::now())],
                total: 1,
            }),
            available: Condvar::new(),
            options,
            max_connections: pool.max_connections,
        }))
    }

    fn acquire(self: &Arc<Self>) -> Result<Arc<ConnectionLease>, StatementError> {
        let mut state = self.state.lock().map_err(|_| pool_lock_error())?;
        loop {
            if let Some((mut connection, idle_since)) = state.idle.pop() {
                drop(state);
                // The server may have closed an idle connection, after `wait_timeout` or a restart
                if idle_since.elapsed() < MYSQL_PING_AFTER_IDLE
                    || connection
                        .mysql_mut()
                        .and_then(|client| client.ping())
                        .is_ok()
                {
                    return Ok(self.lease(connection));
                }
                state = self.state.lock().map_err(|_| pool_lock_error())?;
                state.total -= 1;
                continue;
            }
            if state.total < self.max_connections {
                state.total += 1;
                drop(state);
                match crate::mysql::Client::connect(&self.options) {
                    Ok(client) => return Ok(self.lease(InnerConnection::Mysql(client))),
                    Err(error) => {
                        let mut state = self.state.lock().map_err(|_| pool_lock_error())?;
                        state.total -= 1;
                        self.available.notify_one();
                        return Err(StatementError::new(format!(
                            "failed to open pooled MySQL connection: {error}"
                        )));
                    }
                }
            }
            state = self.available.wait(state).map_err(|_| pool_lock_error())?;
        }
    }

    fn lease(self: &Arc<Self>, connection: InnerConnection) -> Arc<ConnectionLease> {
        ConnectionLease::new(connection, LeaseReturn::Mysql(Arc::clone(self)))
    }

    fn put_back(&self, connection: InnerConnection) {
        if let Ok(mut state) = self.state.lock() {
            state.idle.push((connection, Instant::now()));
            self.available.notify_one();
        }
    }

    fn discard(&self, _connection: InnerConnection) {
        if let Ok(mut state) = self.state.lock() {
            state.total -= 1;
            self.available.notify_one();
        }
    }
}

#[cfg(feature = "sqlite")]
pub(crate) struct SqlitePoolOptions {
    pub(crate) path: std::path::PathBuf,
    pub(crate) mode: crate::sqlite::SqliteMode,
}

#[cfg(feature = "sqlite")]
pub(crate) struct SqlitePool {
    pub(super) state: Mutex<SqliteState>,
    available: Condvar,
    options: SqlitePoolOptions,
    pub(super) max_connections: usize,
}

#[cfg(feature = "sqlite")]
pub(super) struct SqliteState {
    readers: Vec<InnerConnection>,
    pub(super) reader_total: usize,
    pub(super) writer: Option<InnerConnection>,
}

#[cfg(feature = "sqlite")]
impl SqlitePool {
    pub(super) fn new(
        options: SqlitePoolOptions,
        pool: PoolOptions,
    ) -> Result<Arc<Self>, ConnectionError> {
        validate_pool_options(&pool)?;
        if pool.max_connections > 1 && !crate::sqlite::Connection::is_threadsafe() {
            return Err(ConnectionError::new(
                "pooled SQLite connections require a thread-safe SQLite build",
            ));
        }
        let connection = crate::sqlite::Connection::open(&options.path, options.mode)
            .map_err(ConnectionError::new)?;
        let read_only = options.mode == crate::sqlite::SqliteMode::ReadOnly;
        let (readers, reader_total, writer) = if read_only {
            (vec![InnerConnection::Sqlite(connection)], 1, None)
        } else {
            (vec![], 0, Some(InnerConnection::Sqlite(connection)))
        };
        Ok(Arc::new(Self {
            state: Mutex::new(SqliteState {
                readers,
                reader_total,
                writer,
            }),
            available: Condvar::new(),
            options,
            max_connections: pool.max_connections,
        }))
    }

    fn is_read_only(&self) -> bool {
        self.options.mode == crate::sqlite::SqliteMode::ReadOnly
    }

    fn prepare<T: FromRow>(self: &Arc<Self>, query: &str) -> Result<Statement<T>, StatementError> {
        if !self.is_read_only() && self.max_connections == 1 {
            return prepare_on_lease(self.acquire_writer()?, query);
        }
        if !self.is_read_only() && is_obvious_sqlite_write(query) {
            return prepare_on_lease(self.acquire_writer()?, query);
        }
        let reader = self.acquire_reader()?;
        let prepared = reader.connection().sqlite()?.prepare(query)?;
        if self.is_read_only() || prepared.is_read_only() {
            return Ok(Statement::new_sqlite(prepared, reader));
        }
        drop(prepared);
        drop(reader);
        prepare_on_lease(self.acquire_writer()?, query)
    }

    fn acquire_reader(self: &Arc<Self>) -> Result<Arc<ConnectionLease>, StatementError> {
        let capacity = if self.is_read_only() {
            self.max_connections
        } else {
            self.max_connections - 1
        };
        let mut state = self.state.lock().map_err(|_| pool_lock_error())?;
        loop {
            if let Some(connection) = state.readers.pop() {
                drop(state);
                return Ok(self.reader_lease(connection));
            }
            if state.reader_total < capacity {
                state.reader_total += 1;
                drop(state);
                let result = crate::sqlite::Connection::open(&self.options.path, self.options.mode);
                match result {
                    Ok(connection) => {
                        return Ok(self.reader_lease(InnerConnection::Sqlite(connection)));
                    }
                    Err(error) => {
                        let mut state = self.state.lock().map_err(|_| pool_lock_error())?;
                        state.reader_total -= 1;
                        self.available.notify_all();
                        return Err(StatementError::new(error));
                    }
                }
            }
            state = self.available.wait(state).map_err(|_| pool_lock_error())?;
        }
    }

    pub(crate) fn acquire_writer(self: &Arc<Self>) -> Result<Arc<ConnectionLease>, StatementError> {
        if self.is_read_only() {
            return Err(StatementError::new(
                "operation requires a writable SQLite connection",
            ));
        }
        let mut state = self.state.lock().map_err(|_| pool_lock_error())?;
        loop {
            if let Some(connection) = state.writer.take() {
                drop(state);
                return Ok(ConnectionLease::new(
                    connection,
                    LeaseReturn::SqliteWriter(Arc::clone(self)),
                ));
            }
            state = self.available.wait(state).map_err(|_| pool_lock_error())?;
        }
    }

    fn reader_lease(self: &Arc<Self>, connection: InnerConnection) -> Arc<ConnectionLease> {
        ConnectionLease::new(connection, LeaseReturn::SqliteReader(Arc::clone(self)))
    }

    fn put_back_reader(&self, connection: InnerConnection) {
        if let Ok(mut state) = self.state.lock() {
            state.readers.push(connection);
            self.available.notify_one();
        }
    }

    fn put_back_writer(&self, connection: InnerConnection) {
        if let Ok(mut state) = self.state.lock() {
            state.writer = Some(connection);
            self.available.notify_all();
        }
    }
}

#[cfg(feature = "sqlite")]
pub(super) fn is_obvious_sqlite_write(query: &str) -> bool {
    let keyword = first_sql_keyword(query);
    [
        "ALTER",
        "ANALYZE",
        "ATTACH",
        "BEGIN",
        "COMMIT",
        "CREATE",
        "DELETE",
        "DETACH",
        "DROP",
        "END",
        "INSERT",
        "REINDEX",
        "RELEASE",
        "REPLACE",
        "ROLLBACK",
        "SAVEPOINT",
        "UPDATE",
        "VACUUM",
    ]
    .iter()
    .any(|candidate| keyword.eq_ignore_ascii_case(candidate))
}

pub(super) fn pool_lock_error() -> StatementError {
    StatementError::new("connection pool lock is poisoned")
}

pub(super) fn validate_pool_options(options: &PoolOptions) -> Result<(), ConnectionError> {
    if options.max_connections == 0 {
        return Err(ConnectionError::new(
            "maximum pool connections must be greater than zero",
        ));
    }
    Ok(())
}

/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::Arc;

use crate::{Bind, FromRow, Statement, StatementError};

mod pool;

pub(crate) use self::pool::*;

/// Configuration for a database connection pool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolOptions {
    /// Maximum number of physical connections in the pool.
    pub max_connections: usize,
}

impl PoolOptions {
    /// Use exactly one physical connection.
    pub const fn single_connection() -> Self {
        Self { max_connections: 1 }
    }
}

/// Metadata produced by one completed write operation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExecutionResult {
    /// Number of rows affected by the operation.
    pub affected_rows: u64,
    /// Row identifier produced by the operation, or zero when none was produced.
    pub last_insert_row_id: u64,
}

impl Default for PoolOptions {
    fn default() -> Self {
        let workers = std::thread::available_parallelism().map_or(1, |count| count.get());
        Self {
            max_connections: workers,
        }
    }
}

pub(crate) enum InnerConnection {
    #[cfg(feature = "mysql")]
    Mysql(crate::mysql::Client),
    #[cfg(feature = "sqlite")]
    Sqlite(crate::sqlite::Connection),
}

impl InnerConnection {
    pub(crate) fn execute_script(&mut self, sql: &str) -> Result<(), StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => client.execute_script(sql),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => connection.execute_script(sql),
        }
    }

    fn begin(&mut self, read_only: bool) -> Result<(), StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => client.execute_script(if read_only {
                "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY"
            } else {
                "START TRANSACTION"
            }),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => connection.begin_transaction(read_only),
        }
    }

    fn finish(&mut self, commit: bool) -> Result<(), StatementError> {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => {
                client.execute_script(if commit { "COMMIT" } else { "ROLLBACK" })
            }
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => {
                if commit {
                    connection.commit()
                } else {
                    connection.rollback()
                }
            }
        }
    }

    #[allow(clippy::missing_const_for_fn)]
    fn is_autocommit(&self) -> bool {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => !client.in_transaction,
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => connection.is_autocommit(),
        }
    }

    #[allow(clippy::missing_const_for_fn)]
    pub(crate) fn affected_rows(&self) -> u64 {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => client.affected_rows,
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => connection.affected_rows(),
        }
    }

    #[allow(clippy::missing_const_for_fn)]
    pub(crate) fn last_insert_row_id(&self) -> u64 {
        match self {
            #[cfg(feature = "mysql")]
            Self::Mysql(client) => client.last_insert_id,
            #[cfg(feature = "sqlite")]
            Self::Sqlite(connection) => connection.last_insert_row_id(),
        }
    }

    #[cfg(feature = "mysql")]
    #[allow(clippy::missing_const_for_fn)]
    pub(crate) fn mysql_mut(&mut self) -> Result<&mut crate::mysql::Client, StatementError> {
        match self {
            Self::Mysql(client) => Ok(client),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(_) => Err(StatementError::new("operation requires a MySQL connection")),
        }
    }

    #[cfg(feature = "sqlite")]
    #[allow(clippy::missing_const_for_fn)]
    fn sqlite(&self) -> Result<&crate::sqlite::Connection, StatementError> {
        match self {
            Self::Sqlite(connection) => Ok(connection),
            #[cfg(feature = "mysql")]
            Self::Mysql(_) => Err(StatementError::new(
                "operation requires a SQLite connection",
            )),
        }
    }
}

fn reject_transaction_control(sql: &str) -> Result<(), StatementError> {
    if sql
        .split(';')
        .map(first_sql_keyword)
        .any(is_transaction_control_keyword)
    {
        return Err(StatementError::new(
            "transaction-control SQL is not allowed; use Connection::transaction",
        ));
    }
    Ok(())
}

fn is_transaction_control_keyword(keyword: &str) -> bool {
    [
        "BEGIN",
        "COMMIT",
        "RELEASE",
        "ROLLBACK",
        "SAVEPOINT",
        "START",
    ]
    .iter()
    .any(|candidate| keyword.eq_ignore_ascii_case(candidate))
}

fn first_sql_keyword(mut sql: &str) -> &str {
    loop {
        sql = sql.trim_start();
        if let Some(rest) = sql.strip_prefix("--") {
            sql = rest.split_once('\n').map_or("", |(_, rest)| rest);
            continue;
        }
        if let Some(rest) = sql.strip_prefix("/*") {
            sql = rest.split_once("*/").map_or("", |(_, rest)| rest);
            continue;
        }
        return sql
            .split_once(|character: char| !character.is_ascii_alphabetic())
            .map_or(sql, |(keyword, _)| keyword);
    }
}
/// A connection error.
#[derive(Debug)]
pub struct ConnectionError {
    msg: String,
}

impl ConnectionError {
    pub(crate) fn new(msg: impl Into<String>) -> Self {
        Self { msg: msg.into() }
    }
}

impl Display for ConnectionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "Connection error: {}", self.msg)
    }
}
impl Error for ConnectionError {}

/// A pooled database connection.
pub struct Connection {
    source: ConnectionSource,
    rollback_on_drop: bool,
}

#[derive(Clone)]
enum ConnectionSource {
    Pool(ConnectionPool),
    Transaction(Arc<ConnectionLease>),
}

impl Clone for Connection {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            rollback_on_drop: false,
        }
    }
}

impl Connection {
    #[cfg(feature = "mysql")]
    pub(crate) fn from_mysql_options(
        options: crate::mysql::MysqlOptions,
        pool: PoolOptions,
    ) -> Result<Self, ConnectionError> {
        Ok(Self {
            source: ConnectionSource::Pool(ConnectionPool::Mysql(MysqlPool::new(options, pool)?)),
            rollback_on_drop: false,
        })
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn from_sqlite_options(
        options: SqlitePoolOptions,
        pool: PoolOptions,
    ) -> Result<Self, ConnectionError> {
        Ok(Self {
            source: ConnectionSource::Pool(ConnectionPool::Sqlite(SqlitePool::new(options, pool)?)),
            rollback_on_drop: false,
        })
    }

    /// Prepare a statement.
    pub fn prepare<T: FromRow>(
        &self,
        query: impl AsRef<str>,
    ) -> Result<Statement<T>, StatementError> {
        reject_transaction_control(query.as_ref())?;
        match &self.source {
            ConnectionSource::Pool(pool) => pool.prepare(query.as_ref()),
            ConnectionSource::Transaction(lease) => {
                prepare_on_lease(Arc::clone(lease), query.as_ref())
            }
        }
    }

    /// Prepare and bind a query.
    pub fn query<T: FromRow>(
        &self,
        query: impl AsRef<str>,
        params: impl Bind,
    ) -> Result<Statement<T>, StatementError> {
        let mut statement = self.prepare::<T>(query)?;
        statement.bind(params)?;
        Ok(statement)
    }

    /// Read the first returned row, `None` when the query returns no rows.
    pub fn query_first<T: FromRow>(
        &self,
        query: impl AsRef<str>,
        params: impl Bind,
    ) -> Result<Option<T>, StatementError> {
        self.query::<T>(query, params)?.next().transpose()
    }

    /// Read the first returned row.
    pub fn query_some<T: FromRow>(
        &self,
        query: impl AsRef<str>,
        params: impl Bind,
    ) -> Result<T, StatementError> {
        self.query_first::<T>(query, params)?
            .ok_or_else(|| StatementError::new("expected at least one row from query"))
    }

    /// Execute a SQL script.
    pub fn execute_script(&self, sql: &str) -> Result<ExecutionResult, StatementError> {
        if matches!(self.source, ConnectionSource::Transaction(_)) {
            reject_transaction_control(sql)?;
        }
        let lease = match &self.source {
            ConnectionSource::Pool(pool) => pool.acquire_script_connection()?,
            ConnectionSource::Transaction(lease) => Arc::clone(lease),
        };
        let result = lease.active_connection()?.execute_script(sql);
        if let Err(error) = result {
            if error.connection_broken {
                lease.mark_broken();
            }
            // A script that fails after its own BEGIN must not return its open transaction to the pool.
            return Err(match self.source {
                ConnectionSource::Pool(_) => rollback_after_error(&lease, error),
                ConnectionSource::Transaction(_) => error,
            });
        }
        if matches!(self.source, ConnectionSource::Pool(_)) && !lease.connection().is_autocommit() {
            let rollback = lease.finish_transaction(false);
            return Err(match rollback {
                Ok(()) => StatementError::new(
                    "SQL script left a transaction open; use Connection::transaction",
                ),
                Err(error) => StatementError::new(format!(
                    "SQL script left a transaction open and rollback failed: {error}"
                )),
            });
        }
        let connection = lease.connection();
        Ok(ExecutionResult {
            affected_rows: connection.affected_rows(),
            last_insert_row_id: connection.last_insert_row_id(),
        })
    }

    /// Execute a prepared query.
    pub fn execute(
        &self,
        query: impl AsRef<str>,
        params: impl Bind,
    ) -> Result<ExecutionResult, StatementError> {
        let mut statement = self.query::<()>(query, params)?;
        statement.next().transpose()?;
        Ok(statement.execution_result())
    }

    /// Run a closure inside a transaction on one exclusively leased connection.
    pub fn transaction<T, E>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<StatementError> + Display,
    {
        self.run_transaction(false, operation)
    }

    /// Run a closure inside a read-only transaction, which sees one snapshot of the database. A
    /// pooled SQLite database in WAL mode uses a reader connection, so it does not wait for the
    /// writer and the writer does not wait for it. The closure must not write.
    pub fn read_transaction<T, E>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<StatementError> + Display,
    {
        self.run_transaction(true, operation)
    }

    fn run_transaction<T, E>(
        &self,
        read_only: bool,
        operation: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<StatementError> + Display,
    {
        let ConnectionSource::Pool(pool) = &self.source else {
            return Err(E::from(StatementError::new(
                "nested transactions are not supported",
            )));
        };
        let lease = if read_only {
            pool.acquire_snapshot_reader()
        } else {
            pool.acquire_writer()
        }
        .map_err(E::from)?;
        lease.begin_transaction(read_only).map_err(E::from)?;
        let mut transaction = Connection {
            source: ConnectionSource::Transaction(lease),
            rollback_on_drop: true,
        };
        match operation(&transaction) {
            Ok(value) if Arc::strong_count(transaction.transaction_lease()) != 1 => {
                drop(value);
                let error = E::from(StatementError::new(
                    "transaction connections and statements must not escape their closure",
                ));
                let error = rollback_after_error(transaction.transaction_lease(), error);
                transaction.rollback_on_drop = false;
                Err(error)
            }
            Ok(value) => match transaction.transaction_lease().finish_transaction(true) {
                Ok(()) => {
                    transaction.rollback_on_drop = false;
                    Ok(value)
                }
                Err(error) => {
                    let error =
                        rollback_after_error(transaction.transaction_lease(), E::from(error));
                    transaction.rollback_on_drop = false;
                    Err(error)
                }
            },
            Err(error) => {
                let error = rollback_after_error(transaction.transaction_lease(), error);
                transaction.rollback_on_drop = false;
                Err(error)
            }
        }
    }

    fn transaction_lease(&self) -> &Arc<ConnectionLease> {
        let ConnectionSource::Transaction(lease) = &self.source else {
            unreachable!()
        };
        lease
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn sqlite_pool(&self) -> Result<&Arc<SqlitePool>, StatementError> {
        let ConnectionSource::Pool(pool) = &self.source else {
            return Err(StatementError::new(
                "operation is not available on a transaction connection",
            ));
        };
        match pool {
            ConnectionPool::Sqlite(pool) => Ok(pool),
            #[cfg(feature = "mysql")]
            ConnectionPool::Mysql(_) => Err(StatementError::new(
                "operation requires a SQLite connection",
            )),
        }
    }

    #[cfg(feature = "sqlite")]
    pub(crate) const fn is_sqlite(&self) -> bool {
        matches!(
            &self.source,
            ConnectionSource::Pool(ConnectionPool::Sqlite(_))
        )
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if !self.rollback_on_drop {
            return;
        }
        self.rollback_on_drop = false;
        let ConnectionSource::Transaction(lease) = &self.source else {
            return;
        };
        if !lease.connection().is_autocommit() {
            _ = lease.finish_transaction(false);
        }
    }
}

fn rollback_after_error<E>(lease: &ConnectionLease, error: E) -> E
where
    E: From<StatementError> + Display,
{
    if lease.connection().is_autocommit() {
        return error;
    }
    match lease.finish_transaction(false) {
        Ok(()) => error,
        Err(rollback_error) => E::from(StatementError::new(format!(
            "{error}; additionally failed to roll back transaction: {rollback_error}"
        ))),
    }
}

/// Run a query with named arguments.
#[macro_export]
macro_rules! query_args {
    ($t:tt, $db:expr, $query:expr, Args { $($key:ident : $value:expr),* $(,)? } $(,)?) => {{
        (|| -> std::result::Result<_, $crate::StatementError> {
            let mut statement = $db.prepare::<$t>($query)?;
            $(statement.bind_named_value(concat!(":", stringify!($key)), Into::<$crate::Value>::into($value))?;)*
            Ok(statement)
        })()
    }};
}

/// Execute a query with named arguments.
#[macro_export]
macro_rules! execute_args {
    ($db:expr, $query:expr, Args { $($key:ident : $value:expr),* $(,)? } $(,)?) => {{
        (|| -> std::result::Result<_, $crate::StatementError> {
            let mut statement = $db.prepare::<()>($query)?;
            $(statement.bind_named_value(concat!(":", stringify!($key)), Into::<$crate::Value>::into($value))?;)*
            statement.next().transpose()?;
            Ok(statement.execution_result())
        })()
    }};
}

// MARK: Tests
#[cfg(all(test, feature = "sqlite"))]
mod tests;

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{Connection, FromRow, StatementError, Value, preprocess_fts_query};
use serde::{Deserialize, Serialize};
use validate::Validate;

// MARK: IndexQuery
/// The query string of a list route: an optional search query `q`, a `page` and a `limit`
///
/// ```ignore
/// let query = req.validated_query::<IndexQuery>()?;
/// ```
#[derive(Deserialize, Validate)]
#[serde(default)]
pub struct IndexQuery {
    /// The search query
    #[serde(rename = "q")]
    pub query: Option<String>,
    /// The page, from 1
    #[validate(range(min = 1))]
    pub page: i64,
    /// The rows of a page, at most 50
    #[validate(range(min = 1, max = 50))]
    pub limit: i64,
}

impl Default for IndexQuery {
    fn default() -> Self {
        Self {
            query: None,
            page: 1,
            limit: 20,
        }
    }
}

impl IndexQuery {
    /// The search query when it isn't empty
    pub fn search(&self) -> Option<&str> {
        self.query.as_deref().filter(|query| !query.is_empty())
    }

    /// The rows before the page
    pub const fn offset(&self) -> i64 {
        (self.page - 1) * self.limit
    }

    /// The pagination of a response with `total` rows
    pub const fn pagination(&self, total: i64) -> Pagination {
        Pagination {
            page: self.page,
            limit: self.limit,
            total,
        }
    }

    /// The total rows and the rows of the page of a paged query
    ///
    /// ```ignore
    /// let (total, users) = query.fetch_page::<User>(&db, PageQuery {
    ///     table: "users",
    ///     columns: User::columns(),
    ///     conditions: "",
    ///     params: Vec::new(),
    ///     search_columns: &["name"],
    ///     order_by: "created_at DESC",
    /// })?;
    /// ```
    pub fn fetch_page<T: FromRow>(
        &self,
        db: &Connection,
        page: PageQuery,
    ) -> Result<(i64, Vec<T>), StatementError> {
        let PageQuery {
            table,
            columns,
            conditions,
            mut params,
            search_columns,
            order_by,
        } = page;

        let mut conditions = conditions.to_string();
        if let Some(query) = self.search()
            && !search_columns.is_empty()
        {
            if !conditions.is_empty() {
                conditions.push_str(" AND ");
            }
            conditions.push_str(&format!(
                "id IN (SELECT id FROM {table}_fts WHERE {table}_fts MATCH ?)"
            ));
            params.push(preprocess_fts_query(query, search_columns).into());
        }
        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!(" WHERE {conditions}")
        };

        let total = db.query_some::<i64>(
            format!("SELECT COUNT(id) FROM {table}{where_clause}"),
            params.as_slice(),
        )?;
        params.push(self.limit.into());
        params.push(self.offset().into());
        let rows = db
            .query::<T>(
                format!(
                    "SELECT {columns} FROM {table}{where_clause} ORDER BY {order_by} LIMIT ? OFFSET ?"
                ),
                params,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((total, rows))
    }
}

// MARK: PageQuery
/// A paged query of the rows of a table, see [`IndexQuery::fetch_page`]
pub struct PageQuery<'a> {
    /// The table, the search query matches its `{table}_fts` FTS5 table
    pub table: &'a str,
    /// The selected columns
    pub columns: &'a str,
    /// The `WHERE` conditions with `?` parameters, empty for all rows
    pub conditions: &'a str,
    /// The parameters of the conditions
    pub params: Vec<Value>,
    /// The columns the search query matches, empty to ignore the search query
    pub search_columns: &'a [&'a str],
    /// The `ORDER BY` clause
    pub order_by: &'a str,
}

// MARK: Pagination
/// The pagination of a list response
#[derive(Clone, Deserialize, Serialize)]
pub struct Pagination {
    /// The page, from 1
    pub page: i64,
    /// The rows of a page
    pub limit: i64,
    /// The rows of all pages
    pub total: i64,
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_index_query() {
        let query = IndexQuery {
            query: Some(String::new()),
            page: 3,
            limit: 10,
        };
        assert_eq!(query.search(), None);
        assert_eq!(query.offset(), 20);
        assert_eq!(query.pagination(42).total, 42);
        assert!(IndexQuery::default().validate().is_ok());
    }

    #[test]
    fn test_fetch_page() {
        let db = Connection::open_sqlite_memory().unwrap();
        db.execute_script(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
            CREATE VIRTUAL TABLE items_fts USING fts5(id UNINDEXED, name);
            INSERT INTO items VALUES (1, 'apple'), (2, 'banana'), (3, 'cherry'), (4, 'apricot');
            INSERT INTO items_fts SELECT id, name FROM items;",
        )
        .unwrap();
        let page = |conditions, params| PageQuery {
            table: "items",
            columns: "name",
            conditions,
            params,
            search_columns: &["name"],
            order_by: "id DESC",
        };

        let query = IndexQuery {
            query: None,
            page: 2,
            limit: 2,
        };
        let (total, names) = query
            .fetch_page::<String>(&db, page("", Vec::new()))
            .unwrap();
        assert_eq!(total, 4);
        assert_eq!(names, ["banana", "apple"]);

        let query = IndexQuery {
            query: Some("ap".to_string()),
            ..IndexQuery::default()
        };
        let (total, names) = query
            .fetch_page::<String>(&db, page("id > ?", vec![Value::from(1)]))
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(names, ["apricot"]);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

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
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::{CStr, c_char};

/// Preprocess a user-supplied search string into a safe FTS5 query expression.
/// FTS5 keyword operators (AND, OR, NOT) are preserved so callers can use them
/// intentionally, like `column:word` filters. Every word becomes a quoted prefix search, so
/// its punctuation can't form other FTS5 syntax or cause parse errors. Without any word the
/// query is an empty phrase, which matches nothing.
pub fn preprocess_fts_query(q: &str) -> String {
    const FTS5_KEYWORDS: &[&str] = &["AND", "OR", "NOT"];

    let mut parts: Vec<String> = Vec::new();
    for token in q.split_whitespace() {
        if FTS5_KEYWORDS.contains(&token) {
            // Drop operators without a preceding term
            if parts
                .last()
                .is_some_and(|prev| !FTS5_KEYWORDS.contains(&prev.as_str()))
            {
                parts.push(token.to_string());
            }
        } else {
            let (column, term) = match token.split_once(':') {
                Some((column, term))
                    if column.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                        && column
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_') =>
                {
                    (Some(column), term)
                }
                _ => (None, token),
            };
            let term = term.trim_end_matches('*');
            if !term.is_empty() {
                let term = format!("\"{}\"*", term.replace('"', "\"\""));
                parts.push(match column {
                    Some(column) => format!("{column}:{term}"),
                    None => term,
                });
            }
        }
    }
    if parts
        .last()
        .is_some_and(|last| FTS5_KEYWORDS.contains(&last.as_str()))
    {
        parts.pop();
    }
    if parts.is_empty() {
        return "\"\"".to_string();
    }
    parts.join(" ")
}

pub(crate) fn optional_string(value: *const c_char) -> Option<String> {
    if value.is_null() {
        None
    } else {
        Some(
            // SAFETY: value is non-null and points to a SQLite-owned NUL-terminated string.
            unsafe { CStr::from_ptr(value) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn quotes_terms_and_keeps_operators() {
        assert_eq!(preprocess_fts_query("hello world*"), r#""hello"* "world"*"#);
        assert_eq!(
            preprocess_fts_query("AND e-mail OR OR body:c++ a-b:c NOT"),
            r#""e-mail"* OR body:"c++"* "a-b:c"*"#
        );
        assert_eq!(
            preprocess_fts_query(r#"say "hi" * (x)"#),
            r#""say"* """hi"""* "(x)"*"#
        );
        assert_eq!(preprocess_fts_query("  * NOT"), r#""""#);
    }

    #[test]
    #[cfg(feature = "sqlite-fts5")]
    fn preprocessed_queries_are_valid_fts5() {
        let db = crate::Connection::open_sqlite_memory().unwrap();
        db.execute("CREATE VIRTUAL TABLE notes USING fts5(title)", ())
            .unwrap();
        db.execute("INSERT INTO notes VALUES ('send e-mail about c++')", ())
            .unwrap();
        for (query, count) in [
            ("e-mail", 1),
            ("c++", 1),
            ("title:send", 1),
            ("title:", 0),
            ("e-mail:x", 0),
            (r#"a"b (c"#, 0),
            ("send AND about", 1),
            ("NOT", 0),
        ] {
            let found = db
                .query_some::<i64>(
                    "SELECT COUNT(*) FROM notes WHERE notes MATCH ?",
                    preprocess_fts_query(query),
                )
                .unwrap();
            assert_eq!(found, count, "query: {query}");
        }
    }
}

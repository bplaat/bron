/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use bsql::{Connection, preprocess_fts_query};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    thread_local! {
        static DATABASE: Connection = {
            let database = Connection::open_sqlite_memory().expect("in memory database");
            database
                .execute("CREATE VIRTUAL TABLE notes USING fts5(title, body)", ())
                .expect("FTS5 table");
            database
                .execute("INSERT INTO notes VALUES ('send e-mail', 'about c++ \"quotes\"')", ())
                .expect("FTS5 row");
            database
        };
    }
    let Ok(query) = std::str::from_utf8(data) else {
        return;
    };
    // Every search string becomes a valid FTS5 query
    let query = preprocess_fts_query(query, &["title", "body"]);
    DATABASE.with(|database| {
        if let Err(error) = database.query_some::<i64>(
            "SELECT COUNT(*) FROM notes WHERE notes MATCH ?",
            query.clone(),
        ) {
            panic!("invalid FTS5 query {query:?}: {error:?}");
        }
    });
});

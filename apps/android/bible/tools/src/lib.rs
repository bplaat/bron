/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Shared helpers of the tools that create the Bible app's `.bible` and `.songbundle` files.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use bsql::{Connection, PoolOptions, SqliteMode};
use regex::{Captures, regex};
use small_http::{Request, Status};

// The sites block clients without a browser user agent
const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:162.0) Gecko/20100101 Firefox/162.0";

/// The tables of a `.songbundle` database.
pub const SONGBUNDLE_SCHEMA: &str = "
    CREATE TABLE metadata (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        key TEXT UNIQUE,
        value TEXT
    );
    CREATE TABLE songs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        number TEXT UNIQUE,
        title TEXT,
        text TEXT,
        copyright TEXT
    );
";

/// Creates a new SQLite database at `path` with `schema`, replacing an existing file.
pub fn create_database(path: &str, schema: &str) -> Result<Connection> {
    if Path::new(path).exists() {
        fs::remove_file(path).with_context(|| format!("Can't remove {path}"))?;
    }
    let database = Connection::open_sqlite(
        path,
        SqliteMode::ReadWrite,
        PoolOptions::single_connection(),
    )?;
    database.execute_script(schema)?;
    Ok(database)
}

/// Inserts the key value pairs into the metadata table, with the current time as `scraped_at`.
pub fn insert_metadata(database: &Connection, metadata: &[(&str, &str)]) -> Result<()> {
    let scraped_at = jiff::Timestamp::now().to_string();
    for (key, value) in metadata
        .iter()
        .chain([&("scraped_at", scraped_at.as_str())])
    {
        database.execute(
            "INSERT INTO metadata (key, value) VALUES (?, ?)",
            ((*key).to_owned(), (*value).to_owned()),
        )?;
    }
    Ok(())
}

/// Vacuums and closes the database, then replaces the file at `path` with its gzip compression.
pub fn finish_database(database: Connection, path: &str) -> Result<()> {
    database.execute_script("VACUUM")?;
    drop(database);
    let data = fs::read(path).with_context(|| format!("Can't read {path}"))?;
    fs::write(path, gzip::compress(&data)).with_context(|| format!("Can't write {path}"))?;
    Ok(())
}

/// Fetches the body of `url` as text.
pub fn fetch_text(url: &str) -> Result<String> {
    let response = Request::get(url)
        .header("User-Agent", USER_AGENT)
        .fetch()
        .map_err(|error| anyhow::anyhow!("Can't fetch {url}: {error}"))?;
    if response.status != Status::Ok {
        bail!("Can't fetch {url}: {}", response.status);
    }
    String::from_utf8(response.body).with_context(|| format!("{url} is not valid UTF-8"))
}

/// Shuffles the items in place with the Fisher-Yates algorithm.
pub fn shuffle<T>(items: &mut [T]) -> Result<()> {
    for index in (1..items.len()).rev() {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("{error}"))?;
        let other = u64::from_le_bytes(bytes) % (index as u64 + 1);
        items.swap(index, other as usize);
    }
    Ok(())
}

/// Removes the tags of a HTML fragment and decodes its character references.
pub fn html_text(html: &str) -> String {
    let text = regex!(r"<[^>]*>").replace_all(html, "");
    regex!(r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-z]+);")
        .replace_all(&text, |captures: &Captures<'_>| {
            let entity = &captures[1];
            let character = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .map_or_else(
                        || entity.strip_prefix('#').and_then(|n| n.parse().ok()),
                        |hex| u32::from_str_radix(hex, 16).ok(),
                    )
                    .and_then(char::from_u32),
            };
            character.map_or_else(|| captures[0].to_owned(), String::from)
        })
        .into_owned()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_text_strips_tags_and_decodes_references() {
        assert_eq!(
            html_text("<p class=\"x\">Hij&#x27;s &amp; <b>Hem</b> &#233; &unknown;</p>"),
            "Hij's & Hem \u{e9} &unknown;"
        );
    }

    #[test]
    fn shuffle_keeps_all_items() -> Result<()> {
        let mut items = (0..100).collect::<Vec<_>>();
        shuffle(&mut items)?;
        items.sort_unstable();
        assert_eq!(items, (0..100).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn songbundle_round_trips_through_gzip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.songbundle").display().to_string();
        let database = create_database(&path, SONGBUNDLE_SCHEMA)?;
        insert_metadata(&database, &[("name", "Test")])?;
        database.execute(
            "INSERT INTO songs (number, title, text, copyright) VALUES (?, ?, ?, ?)",
            (
                "1".to_owned(),
                "Title".to_owned(),
                "Text".to_owned(),
                "Copyright".to_owned(),
            ),
        )?;
        finish_database(database, &path)?;
        let data = gzip::decompress(&fs::read(&path)?).context("invalid gzip data")?;
        assert!(data.starts_with(b"SQLite format 3\0"));
        Ok(())
    }
}

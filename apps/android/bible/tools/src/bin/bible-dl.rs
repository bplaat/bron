/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Downloads a Bible translation from debijbel.nl like websites into a `.bible` file.

use std::collections::HashMap;
use std::sync::mpsc;
use std::{env, process};

use anyhow::{Context, Result, bail};
use bible_tools::{create_database, fetch_text, finish_database, insert_metadata, shuffle};
use bsql::{Bind, Connection};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use threadpool::ThreadPool;

const SOURCE_URLS: [&str; 2] = [
    "https://www.debijbel.nl/bijbel",
    "https://www.die-bibel.de/bibel",
];
const DOWNLOAD_THREAD_COUNT: usize = 32;

const SCHEMA: &str = "
    CREATE TABLE metadata (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        key TEXT UNIQUE,
        value TEXT
    );
    CREATE TABLE testaments (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        key TEXT UNIQUE,
        name TEXT
    );
    CREATE TABLE books (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        testament_id INT,
        key TEXT UNIQUE,
        name TEXT,
        FOREIGN KEY (testament_id) REFERENCES testaments (id)
    );
    CREATE TABLE chapters (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        book_id INT,
        number INT,
        FOREIGN KEY (book_id) REFERENCES books (id)
    );
    CREATE TABLE verses (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        chapter_id INT,
        number TEXT,
        text TEXT,
        is_subtitle BOOL,
        is_last BOOL,
        FOREIGN KEY (chapter_id) REFERENCES chapters (id)
    );
";

// MARK: Page data
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    abbreviation: String,
    abbreviation_local: String,
    name_local: String,
    copyright: String,
    language: Language,
    updated_at: String,
    testaments: Vec<Testament>,
}

#[derive(Deserialize)]
struct Language {
    id: String,
}

#[derive(Deserialize)]
struct Testament {
    abbreviation: String,
    books: Vec<Book>,
}

#[derive(Deserialize)]
struct Book {
    id: String,
    name: String,
    chapters: Vec<BookChapter>,
}

#[derive(Deserialize)]
struct BookChapter {
    number: String,
}

#[derive(Deserialize)]
struct ChapterData {
    chapter: ChapterContents,
}

#[derive(Deserialize)]
struct ChapterContents {
    content: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    r#type: String,
    content: Option<Vec<SubBlock>>,
}

#[derive(Deserialize)]
struct SubBlock {
    r#type: String,
    content: Option<Content>,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Deserialize)]
struct Part {
    r#type: String,
    content: Option<String>,
}

#[derive(Deserialize)]
struct PageData<T> {
    data: T,
}

// Reads the data of the API request whose URL contains `path` from the page state
fn fetch_page_data<T: DeserializeOwned>(url: &str, path: &str) -> Result<T> {
    let body = fetch_text(url)?;
    let marker = r#"<script id="IBEP-main-state" type="application/json">"#;
    let state = body
        .split_once(marker)
        .and_then(|(_, state)| state.split_once("</script>"))
        .with_context(|| format!("Can't find page state in {url}"))?
        .0;
    let state = serde_json::from_str::<HashMap<String, serde_json::Value>>(state)?;
    let value = state
        .into_iter()
        .find_map(|(key, value)| key.contains(path).then_some(value))
        .with_context(|| format!("Can't find {path} in {url}"))?;
    Ok(serde_json::from_value::<PageData<T>>(value)?.data)
}

// MARK: Verses
struct Chapter {
    id: i64,
    book_key: String,
    number: i64,
}

struct Verse {
    number: Option<String>,
    text: String,
    is_subtitle: bool,
    is_last: bool,
}

fn push_text(verse: &mut Verse, text: &str) {
    if text != " " {
        verse.text.push_str(text);
    }
}

fn parse_verses(blocks: Vec<Block>) -> Result<Vec<Verse>> {
    let mut verses: Vec<Verse> = Vec::new();
    for block in blocks {
        match block.r#type.as_str() {
            "paragraph" => {
                let Some(content) = block.content else {
                    continue;
                };
                for (index, subblock) in content.into_iter().enumerate() {
                    match (subblock.r#type.as_str(), subblock.content) {
                        ("text", Some(Content::Text(text))) => match verses.last_mut() {
                            Some(verse) if index != 0 && verse.is_subtitle => {
                                verse.text.push_str(&text);
                            }
                            _ => verses.push(Verse {
                                number: None,
                                text,
                                is_subtitle: true,
                                is_last: true,
                            }),
                        },
                        ("verse-number", Some(Content::Text(number))) => verses.push(Verse {
                            number: Some(number),
                            text: String::new(),
                            is_subtitle: false,
                            is_last: false,
                        }),
                        ("verse-text" | "char", content) => {
                            let Some(verse) = verses.last_mut() else {
                                continue;
                            };
                            if index == 0 {
                                verse.text.push('\n');
                            }
                            match content {
                                Some(Content::Text(text)) => push_text(verse, &text),
                                Some(Content::Parts(parts)) => {
                                    for part in parts {
                                        match (part.r#type.as_str(), part.content) {
                                            ("verse-text", Some(text)) => push_text(verse, &text),
                                            ("study", _) => {}
                                            (r#type, _) => bail!("Unknown part type: {type}"),
                                        }
                                    }
                                }
                                None => bail!("Verse text without content"),
                            }
                        }
                        ("ref", _) => {
                            if let (Some(verse), Some(text)) = (verses.last_mut(), subblock.text) {
                                verse.text.push_str(&text);
                            }
                        }
                        ("study", _) => {}
                        (r#type, _) => bail!("Unknown or invalid subblock type: {type}"),
                    }
                }
                if let Some(verse) = verses.last_mut() {
                    verse.is_last = true;
                }
            }
            "table" => {}
            r#type => bail!("Unknown block type: {type}"),
        }
    }
    Ok(verses)
}

// MARK: Main
// Inserts a row and returns its id
fn insert(database: &Connection, query: &str, params: impl Bind) -> Result<i64> {
    Ok(i64::try_from(
        database.execute(query, params)?.last_insert_row_id,
    )?)
}

fn language_code(language: &str) -> Result<&'static str> {
    Ok(match language {
        "eng" => "en",
        "nld" => "nl",
        "deu" => "de",
        _ => bail!("Unknown language: {language}"),
    })
}

fn testament_name(language: &str, testament: &str) -> Result<&'static str> {
    Ok(match (language, testament) {
        ("nld", "OT") => "Oude Testament",
        ("nld", "NT") => "Nieuwe Testament",
        ("nld", "DC") => "Deuterocanonieke boeken",
        ("eng", "OT") => "Old Testament",
        ("eng", "NT") => "New Testament",
        ("eng", "DC") => "Deuterocanonical books",
        ("deu", "OT") => "Altes Testament",
        ("deu", "NT") => "Neues Testament",
        ("deu", "DC") => "Deuterokanonische Bücher",
        _ => bail!("Unknown testament {testament} in language {language}"),
    })
}

fn parse_args() -> Result<(String, String)> {
    let mut translation = None;
    let mut output = None;
    let mut iter = env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-o" | "--output" => output = Some(iter.next().context("Missing output file")?),
            "-h" | "--help" => {
                println!("Usage: bible-dl <translation> [-o output]");
                process::exit(0);
            }
            _ => translation = Some(arg),
        }
    }
    let translation = translation.context("Missing translation, see --help")?;
    let output = output.unwrap_or_else(|| format!("{translation}.bible"));
    Ok((translation.to_uppercase(), output))
}

fn main() -> Result<()> {
    let (translation, path) = parse_args()?;
    for source_url in SOURCE_URLS {
        println!("Downloading {translation} metadata from {source_url}...");
        let Ok(metadata) =
            fetch_page_data::<Metadata>(&format!("{source_url}/{translation}/GEN.1"), "/metadata")
        else {
            continue;
        };
        if metadata.abbreviation != translation {
            continue;
        }

        let database = create_database(&path, SCHEMA)?;
        let language = metadata.language.id.as_str();
        insert_metadata(
            &database,
            &[
                ("name", &metadata.name_local),
                ("abbreviation", &metadata.abbreviation_local),
                ("language", language_code(language)?),
                ("copyright", &metadata.copyright),
                ("released_at", &metadata.updated_at),
            ],
        )?;

        // Write the testaments, books and chapters
        let mut chapters = Vec::new();
        for testament in &metadata.testaments {
            let testament_id = insert(
                &database,
                "INSERT INTO testaments (key, name) VALUES (?, ?)",
                (
                    testament.abbreviation.clone(),
                    testament_name(language, &testament.abbreviation)?.to_owned(),
                ),
            )?;
            for book in &testament.books {
                let book_id = insert(
                    &database,
                    "INSERT INTO books (testament_id, key, name) VALUES (?, ?, ?)",
                    (testament_id, book.id.clone(), book.name.clone()),
                )?;
                for chapter in &book.chapters {
                    let number = chapter.number.parse::<i64>()?;
                    let id = insert(
                        &database,
                        "INSERT INTO chapters (book_id, number) VALUES (?, ?)",
                        (book_id, number),
                    )?;
                    chapters.push(Chapter {
                        id,
                        book_key: book.id.clone(),
                        number,
                    });
                }
            }
        }

        // Download the chapters in a random order
        shuffle(&mut chapters)?;
        let pool = ThreadPool::new_fixed(DOWNLOAD_THREAD_COUNT);
        let (tx, rx) = mpsc::channel();
        for chapter in chapters {
            let url = format!(
                "{source_url}/{translation}/{}.{}",
                chapter.book_key, chapter.number
            );
            let tx = tx.clone();
            pool.execute(move || {
                println!("Downloading {}.{}...", chapter.book_key, chapter.number);
                let verses = fetch_page_data::<ChapterData>(&url, "/chapters")
                    .and_then(|data| parse_verses(data.chapter.content))
                    .map(|verses| (chapter.id, verses))
                    .with_context(|| format!("Can't download {url}"));
                _ = tx.send(verses);
            });
        }
        drop(tx);

        for verses in rx {
            let (chapter_id, verses) = verses?;
            database.transaction(|database| -> Result<()> {
                for verse in verses {
                    database.execute(
                        "INSERT INTO verses (chapter_id, number, text, is_subtitle, is_last) VALUES (?, ?, ?, ?, ?)",
                        (chapter_id, verse.number, verse.text, verse.is_subtitle, verse.is_last),
                    )?;
                }
                Ok(())
            })?;
        }
        pool.join();
        return finish_database(database, &path);
    }
    bail!("Can't find translation {translation}")
}

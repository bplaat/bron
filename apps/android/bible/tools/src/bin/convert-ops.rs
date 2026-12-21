/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Converts an OPS (Opwekking Projectie Systeem 7) database JSON dump to a `.songbundle` file.

use std::{env, fs, process};

use anyhow::{Context, Result};
use bible_tools::{SONGBUNDLE_SCHEMA, create_database, finish_database, insert_metadata, shuffle};
use serde::Deserialize;

#[derive(Default)]
struct Args {
    name: String,
    abbreviation: String,
    language: String,
    copyright: String,
    songs: String,
    lyrics: String,
    output: Option<String>,
}

fn parse_args() -> Result<Args> {
    let mut args = Args::default();
    let mut iter = env::args().skip(1);
    while let Some(arg) = iter.next() {
        let value = match arg.as_str() {
            "--name" => &mut args.name,
            "--abbreviation" => &mut args.abbreviation,
            "--language" => &mut args.language,
            "--copyright" => &mut args.copyright,
            "--songs" => &mut args.songs,
            "--lyrics" => &mut args.lyrics,
            "-o" | "--output" => args.output.insert(String::new()),
            _ => {
                println!(
                    "Usage: convert-ops --name <name> --abbreviation <abbr> --language <lang> \
                     --copyright <text> --songs <songs.json> --lyrics <lyrics.json> [-o output]"
                );
                process::exit(if arg == "-h" || arg == "--help" { 0 } else { 1 });
            }
        };
        *value = iter
            .next()
            .with_context(|| format!("Missing value for {arg}"))?;
    }
    Ok(args)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Song {
    #[serde(rename = "ID")]
    id: i64,
    song_number: serde_json::Number,
    title: String,
    copyright_text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Lyric {
    #[serde(rename = "SongID")]
    song_id: i64,
    r#type: i64,
    lyrics: String,
}

// Reads a JSON lines table dump
fn read_table<T: for<'de> Deserialize<'de>>(path: &str) -> Result<Vec<T>> {
    fs::read_to_string(path)
        .with_context(|| format!("Can't read {path}"))?
        .lines()
        .map(|line| serde_json::from_str(line).with_context(|| format!("Invalid row in {path}")))
        .collect()
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let path = args
        .output
        .unwrap_or_else(|| format!("{}.songbundle", args.abbreviation));
    let database = create_database(&path, SONGBUNDLE_SCHEMA)?;
    insert_metadata(
        &database,
        &[
            ("name", &args.name),
            ("abbreviation", &args.abbreviation.to_uppercase()),
            ("language", &args.language),
            ("copyright", &args.copyright),
        ],
    )?;

    let songs = read_table::<Song>(&args.songs)?;
    let mut lyrics = read_table::<Lyric>(&args.lyrics)?;
    shuffle(&mut lyrics)?;
    for lyric in lyrics.iter().filter(|lyric| lyric.r#type == 0) {
        let song = songs
            .iter()
            .find(|song| song.id == lyric.song_id)
            .with_context(|| format!("Can't find song {}", lyric.song_id))?;
        database.execute(
            "INSERT INTO songs (number, title, text, copyright) VALUES (?, ?, ?, ?)",
            (
                song.song_number.to_string(),
                song.title.clone(),
                lyric.lyrics.replace("\r\n", "\n"),
                song.copyright_text.replace("\r\n", "\n"),
            ),
        )?;
    }
    finish_database(database, &path)
}

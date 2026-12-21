/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Downloads the Opwekking songs into a `.songbundle` file.

use std::sync::mpsc;
use std::time::Duration;
use std::{env, process, thread};

use anyhow::{Context, Result};
use bible_tools::{
    SONGBUNDLE_SCHEMA, create_database, fetch_text, finish_database, html_text, insert_metadata,
    shuffle,
};
use regex::regex;
use threadpool::ThreadPool;

const BASE_URL: &str = "https://dagelijksebroodkruimels.nl/songteksten/opwekking/";
const DOWNLOAD_THREAD_COUNT: usize = 16;

// Opwekking 666 doesn't exist and the others give an internal server error
const SKIPPED_SONGS: [u32; 5] = [163, 229, 230, 666, 739];

struct Args {
    max_number: u32,
    output: String,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        max_number: 870,
        output: "opw.songbundle".to_owned(),
    };
    let mut iter = env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-o" | "--output" => args.output = iter.next().context("Missing output file")?,
            "-h" | "--help" => {
                println!("Usage: scrape-opwekking [max_number] [-o output]");
                process::exit(0);
            }
            _ => args.max_number = arg.parse().context("Invalid max number")?,
        }
    }
    Ok(args)
}

fn fetch_song(number: u32) -> Result<(String, String)> {
    let body = fetch_text(&format!("{BASE_URL}{number}"))?;
    let title = regex!(r#"<h1 class="text-2xl font-bold text-center">([^<]*)</h1>"#)
        .captures(&body)
        .context("Can't find title element")?;
    let lyrics = regex!(
        r#"(?s)<div class="px-2 md:px-0 text-lg leading-8 font-normal text-gray-600 text-center">(.*?)</div></div>"#
    )
    .captures(&body)
    .context("Can't find song text element")?;
    let text = regex!(r"(?s)<p[^>]*>(.*?)</p>")
        .captures_iter(&lyrics[1])
        .map(|paragraph| html_text(&paragraph[1]) + "\n")
        .collect();
    Ok((html_text(&title[1]), text))
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let database = create_database(&args.output, SONGBUNDLE_SCHEMA)?;
    let year = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date()
        .year();
    let copyright = format!("Copyright © {year} Stichting Opwekking");
    insert_metadata(
        &database,
        &[
            ("name", "Opwekking"),
            ("abbreviation", "OPW"),
            ("language", "nl"),
            ("copyright", &copyright),
        ],
    )?;

    // Download the songs in a random order, slowly because of rate limiting
    let mut numbers = (1..=args.max_number)
        .filter(|number| !SKIPPED_SONGS.contains(number))
        .collect::<Vec<_>>();
    shuffle(&mut numbers)?;
    let pool = ThreadPool::new_fixed(DOWNLOAD_THREAD_COUNT);
    let (tx, rx) = mpsc::channel();
    for number in numbers {
        let tx = tx.clone();
        pool.execute(move || {
            println!("Downloading Opwekking {number}...");
            let song = fetch_song(number)
                .map(|(title, text)| (number, title, text))
                .with_context(|| format!("Failed to download Opwekking {number}"));
            _ = tx.send(song);
            thread::sleep(Duration::from_secs(2));
        });
    }
    drop(tx);

    for song in rx {
        let (number, title, text) = song?;
        database.execute(
            "INSERT INTO songs (number, title, text, copyright) VALUES (?, ?, ?, ?)",
            (number.to_string(), title, text, copyright.clone()),
        )?;
    }
    pool.join();
    finish_database(database, &args.output)
}

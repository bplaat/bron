/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Prints the metadata and pictures of music files.

fn main() {
    for path in std::env::args_os().skip(1) {
        println!("{}:", path.display());
        match audio_metadata::read(&path) {
            Ok(metadata) => println!("{metadata:#?}"),
            Err(error) => println!("{error}"),
        }
        for picture in audio_metadata::read_pictures(&path).unwrap_or_default() {
            println!(
                "{:?} picture: {}, {} bytes {:?}",
                picture.kind,
                picture.mime,
                picture.data.len(),
                picture.description
            );
        }
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use bassiemusic::context::library_from_env;
use bassiemusic_shared::spotify_import::{import, is_export_file};
use small_web_framework::commands::Command;
use uuid::Uuid;

pub(crate) fn command() -> Command {
    Command::new(
        "import-spotify",
        "Import the data of Spotify for a user, also while the server is running",
    )
    .arg(
        "path",
        "The zip that Spotify emails, a folder with its files or one of its files",
    )
    .required_option(
        "email",
        "email",
        "Email of the user to import the data for",
    )
    .run(|args| {
        let library = library_from_env()?;
        let email = args.value("email");
        let user_id = library
            .database
            .query_first::<Uuid>("SELECT id FROM users WHERE email = ?", email.to_string())?
            .with_context(|| format!("No user with the email {email}"))?;
        let files = read_files(Path::new(args.value("path")))?;
        if files.is_empty() {
            bail!("No files of the data of Spotify, like Playlist1.json or YourLibrary.json");
        }
        let mut queued = 0;
        for (name, data) in files {
            let file = serde_json::from_slice(&data).with_context(|| format!("Can't read {name}"))?;
            let result = import(&library.database, user_id, file)?;
            println!(
                "{name}: {} playlists, {} likes, {} plays, {} queued",
                result.playlists, result.likes, result.plays, result.queued
            );
            queued += result.queued;
        }
        if queued > 0 {
            println!(
                "The server looks up the {queued} queued tracks, albums and artists after its next scan"
            );
        }
        Ok(())
    })
}

/// The files of the export that can be imported, with their names. A file that is given itself is
/// always read.
fn read_files(path: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
    };
    let mut files = Vec::new();
    if path.is_dir() {
        read_folder(path, &mut files)?;
    } else if path.extension().is_some_and(|extension| extension == "zip") {
        let mut archive = zip::ZipArchive::new(
            File::open(path).with_context(|| format!("Can't open {}", path.display()))?,
        )?;
        for index in 0..archive.len() {
            let mut file = archive.by_index(index)?;
            let Some(name) = file.name().rsplit('/').next().map(str::to_string) else {
                continue;
            };
            if file.is_file() && is_export_file(&name) {
                let mut data = Vec::new();
                file.read_to_end(&mut data)?;
                files.push((name, data));
            }
        }
    } else {
        let data = fs::read(path).with_context(|| format!("Can't read {}", path.display()))?;
        files.push((name(path).unwrap_or_default(), data));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn read_folder(folder: &Path, files: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            read_folder(&path, files)?;
        } else if let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            && is_export_file(&name)
        {
            files.push((name, fs::read(&path)?));
        }
    }
    Ok(())
}

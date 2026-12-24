/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Keeps the library the same as the music folder, see docs/architecture.md.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fs, thread};

use anyhow::{Context as _, Result, anyhow, bail};
use audio_metadata::PictureKind;
use bsql::Connection;
use jiff::Timestamp;
use uuid::Uuid;

use crate::covers::{Covers, MAX_FILE_SIZE};
use crate::database::{all, change};
use crate::library::{BATCH_SIZE, Changes, remove_unused};
use crate::scanner::refresh::{folder_range, is_unfinished};
pub(crate) use crate::scanner::refresh::{refresh_albums, refresh_artists};
pub use crate::scanner::tags::is_same_duration;
use crate::scanner::tags::{LostTrack, LostTracks, ReadFile, save_file};
pub use crate::scanner::walk::AUDIO_EXTENSIONS;
use crate::scanner::walk::{File, Walk};

mod refresh;
mod tags;
#[cfg(test)]
mod tests;
mod walk;

const MAX_ERRORS: usize = 1000;

// MARK: Status
/// A file that can't be read
#[derive(Clone, Debug)]
pub struct ScanError {
    /// Path relative to the music folder
    pub path: String,
    /// What went wrong
    pub message: String,
}

/// The progress of the current scan, or the result of the last one
#[derive(Clone, Default)]
pub struct ScanStatus {
    /// Whether a scan is running
    pub scanning: bool,
    /// Number of files that are done
    pub scanned_files: usize,
    /// Number of files in the music folder
    pub total_files: usize,
    /// When the last scan finished
    pub last_scan_at: Option<Timestamp>,
    /// The files that can't be read
    pub errors: Vec<ScanError>,
}

// MARK: Scanner
/// Runs one scan at a time
#[derive(Default)]
pub struct Scanner {
    status: Mutex<ScanStatus>,
    busy: Mutex<()>,
}

/// Ends the scan, also when it failed
struct RunningScan<'a>(&'a Scanner);

impl Drop for RunningScan<'_> {
    fn drop(&mut self) {
        self.0.lock().scanning = false;
    }
}

impl Scanner {
    /// The progress of the current scan, or the result of the last one
    pub fn status(&self) -> ScanStatus {
        self.lock().clone()
    }

    /// Scan a music folder, does nothing when a scan is already running. A full scan also reads the
    /// files again that did not change.
    pub fn scan(
        &self,
        database: &Connection,
        covers: &Covers,
        music_path: &Path,
        full: bool,
    ) -> Result<()> {
        {
            let mut status = self.lock();
            if status.scanning {
                return Ok(());
            }
            *status = ScanStatus {
                scanning: true,
                last_scan_at: status.last_scan_at,
                ..Default::default()
            };
        }
        let _running = RunningScan(self);
        let _busy = self.pause();
        let scan = Scan {
            scanner: self,
            database,
            covers,
            music_path,
            full,
        };
        if let Err(error) = scan.run() {
            self.add_error(String::new(), error.to_string());
            return Err(error);
        }
        self.lock().last_scan_at = Some(Timestamp::now());
        Ok(())
    }

    /// Hold off scans while something else changes the tracks, waits for a scan that is running
    pub fn pause(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock(&self) -> MutexGuard<'_, ScanStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add_error(&self, path: String, message: String) {
        log::warn!("Can't scan {path:?}: {message}");
        let mut status = self.lock();
        if status.errors.len() < MAX_ERRORS {
            status.errors.push(ScanError { path, message });
        }
    }
}

/// Delete the albums and artists without tracks, and set the details of the others that come from
/// their tracks
pub fn refresh(database: &Connection, changes: &mut Changes) -> Result<()> {
    change(database, |db, revisions| {
        remove_unused(db, revisions, changes)
    })?;
    refresh_albums(database, changes)?;
    refresh_artists(database)
}

// MARK: Scan
/// The row of a file
struct Row {
    id: Uuid,
    size: i64,
    modified_at: i64,
    is_missing: bool,
}

struct Scan<'a> {
    scanner: &'a Scanner,
    database: &'a Connection,
    covers: &'a Covers,
    music_path: &'a Path,
    full: bool,
}

impl Scan<'_> {
    fn run(&self) -> Result<()> {
        let mut walk = Walk::new(self.music_path)
            .with_context(|| format!("Can't read {}", self.music_path.display()))?;
        for error in walk.errors.drain(..) {
            self.scanner.add_error(error.path, error.message);
        }
        self.scanner.lock().total_files = walk.tracks.len();
        // An empty folder is most likely a drive that is not mounted
        if walk.tracks.is_empty() {
            log::info!("No music files in {}", self.music_path.display());
            return Ok(());
        }

        let (rows, mut lost) = self.compare(&walk)?;
        let mut changed_files = Vec::new();
        let mut found = Vec::new();
        for file in &walk.tracks {
            match rows.get(file.path.as_str()) {
                Some(row)
                    if !self.full
                        && (row.size, row.modified_at) == (file.size, file.modified_at) =>
                {
                    if row.is_missing {
                        found.push(row.id);
                    }
                }
                _ => changed_files.push(file),
            }
        }
        self.scanner.lock().scanned_files = walk.tracks.len() - changed_files.len();

        let mut changes = Changes::default();
        let unfinished = is_unfinished(self.database)?;
        if unfinished {
            changes
                .albums
                .extend(all::<Uuid>(self.database, "SELECT id FROM albums", ())?);
        }
        if !changed_files.is_empty() || !found.is_empty() || lost.has_new() {
            self.set_unfinished(true)?;
        }
        let is_first_scan = rows.is_empty() && lost.is_empty();
        let has_images = self.scan_images(&walk, &mut changes)?;
        let has_files = self.save_files(&changed_files, &mut changes, &mut lost, is_first_scan)?;
        let lost = lost.into_new();
        self.set_missing(&found, None, &mut changes)?;
        self.set_missing(&lost, Some(Timestamp::now()), &mut changes)?;
        if unfinished || has_images || has_files || !found.is_empty() || !lost.is_empty() {
            refresh(self.database, &mut changes)?;
            self.covers.prune(
                &all::<String>(
                    self.database,
                    "SELECT cover_id FROM tracks WHERE cover_id IS NOT NULL
                        UNION SELECT cover_id FROM albums WHERE cover_id IS NOT NULL
                        UNION SELECT cover_id FROM artists WHERE cover_id IS NOT NULL
                        UNION SELECT image_id FROM artists WHERE image_id IS NOT NULL
                        UNION SELECT cover_id FROM images WHERE cover_id IS NOT NULL",
                    (),
                )?
                .into_iter()
                .collect(),
            )?;
            self.set_unfinished(false)?;
        }
        log::info!(
            "Scanned {} music files, {} new or changed, {} gone",
            walk.tracks.len(),
            changed_files.len(),
            lost.len()
        );
        Ok(())
    }

    /// The rows of the files by path, and the tracks without a file
    fn compare(&self, walk: &Walk) -> Result<(HashMap<String, Row>, LostTracks)> {
        let paths = walk
            .tracks
            .iter()
            .map(|file| file.path.as_str())
            .collect::<HashSet<_>>();
        let mut rows = HashMap::new();
        let mut lost = LostTracks::default();
        for (id, path, size, modified_at, is_missing, identity, duration_ms) in all::<(
            Uuid,
            Option<String>,
            i64,
            i64,
            bool,
            String,
            i64,
        )>(
            self.database,
            "SELECT id, path, size, modified_at, missing_at IS NOT NULL, identity, duration_ms FROM tracks",
            (),
        )? {
            match path {
                Some(path) if paths.contains(path.as_str()) || walk.is_unreadable(&path) => {
                    let row = Row {
                        id,
                        size,
                        modified_at,
                        is_missing,
                    };
                    rows.insert(path, row);
                }
                path => lost.insert(
                    identity,
                    LostTrack {
                        id,
                        duration_ms,
                        size,
                        is_new: path.is_some() && !is_missing,
                    },
                ),
            }
        }
        Ok((rows, lost))
    }

    /// Remember that the albums and artists have to be refreshed when this scan does not finish
    fn set_unfinished(&self, unfinished: bool) -> Result<()> {
        self.database.execute(
            if unfinished {
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('scan_unfinished', '1')"
            } else {
                "DELETE FROM settings WHERE key = 'scan_unfinished'"
            },
            (),
        )?;
        Ok(())
    }

    // MARK: Files
    /// Read the changed files in parallel, while the files that are already read are saved. Returns
    /// whether there were any.
    fn save_files(
        &self,
        files: &[&File],
        changes: &mut Changes,
        lost: &mut LostTracks,
        is_first_scan: bool,
    ) -> Result<bool> {
        let folder_name = self
            .music_path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let mut has_files = false;
        let mut save = |files: Vec<ReadFile>| {
            has_files |= !files.is_empty();
            change(self.database, |db, revisions| {
                for file in files {
                    save_file(
                        db,
                        revisions,
                        changes,
                        lost,
                        &folder_name,
                        is_first_scan,
                        file,
                    )?;
                }
                Ok(())
            })
        };
        let mut read_files = Vec::new();
        for files in files.chunks(BATCH_SIZE) {
            read_files = thread::scope(|scope| {
                let reader = scope.spawn(|| self.read_files(files));
                save(read_files)?;
                reader.join().map_err(|_| anyhow!("Reading files failed"))
            })?;
        }
        save(read_files)?;
        Ok(has_files)
    }

    /// Read files on all the cores, in the order of the paths
    fn read_files(&self, files: &[&File]) -> Vec<ReadFile> {
        let next = AtomicUsize::new(0);
        let read_files = Mutex::new(Vec::new());
        let read = || {
            while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                // A bug in reading one file must not stop the scan
                let result = catch_unwind(AssertUnwindSafe(|| self.read_file(file)))
                    .unwrap_or_else(|_| Err(anyhow!("reading it failed")));
                match result {
                    Ok(read_file) => read_files
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .extend(read_file),
                    Err(error) => self.scanner.add_error(file.path.clone(), error.to_string()),
                }
                self.scanner.lock().scanned_files += 1;
            }
        };
        let threads = thread::available_parallelism().map_or(1, usize::from);
        thread::scope(|scope| {
            for _ in 0..threads.min(8) {
                scope.spawn(read);
            }
        });
        let mut read_files = read_files.into_inner().unwrap_or_default();
        read_files.sort_by(|a, b| a.file.path.cmp(&b.file.path));
        read_files
    }

    /// Read the metadata and cover of a file, none when it is still being written
    fn read_file(&self, file: &File) -> Result<Option<ReadFile>> {
        let path = self.music_path.join(&file.path);
        let metadata = audio_metadata::read(&path)?;
        let cover_id = if metadata.has_picture {
            let pictures = audio_metadata::read_pictures(&path)?;
            let front = pictures
                .iter()
                .position(|picture| picture.kind == PictureKind::FrontCover)
                .unwrap_or(0);
            match pictures.get(front) {
                Some(picture) => self.covers.store(&picture.data)?,
                None => None,
            }
        } else {
            None
        };
        if File::new(file.path.clone(), &fs::metadata(path)?) != *file {
            log::info!("{:?} is still being written", file.path);
            return Ok(None);
        }
        Ok(Some(ReadFile {
            file: file.clone(),
            metadata,
            cover_id,
        }))
    }

    /// Show or hide tracks of which the file came back or is gone
    fn set_missing(
        &self,
        ids: &[Uuid],
        missing_at: Option<Timestamp>,
        changes: &mut Changes,
    ) -> Result<()> {
        for ids in ids.chunks(BATCH_SIZE) {
            change(self.database, |db, revisions| {
                for id in ids {
                    // A track that is also on the connected server goes back to only being there
                    db.execute(
                        "UPDATE tracks SET missing_at = IIF(remote, NULL, ?1), path = IIF(remote AND ?2, NULL, path),
                            downloaded = IIF(remote AND ?2, 0, downloaded), revision = ?3, updated_at = ?4 WHERE id = ?5",
                        (missing_at, missing_at.is_some(), revisions.next(), revisions.now, *id),
                    )?;
                    changes.albums.extend(all::<Uuid>(
                        db,
                        "SELECT album_id FROM tracks WHERE id = ?",
                        *id,
                    )?);
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    // MARK: Images
    /// Read the changed cover images and add the albums in their folders to the changes. Returns
    /// whether there were any.
    fn scan_images(&self, walk: &Walk, changes: &mut Changes) -> Result<bool> {
        let mut rows = all::<(String, i64, i64)>(
            self.database,
            "SELECT path, size, modified_at FROM images",
            (),
        )?
        .into_iter()
        .map(|(path, size, modified_at)| (path, (size, modified_at)))
        .collect::<HashMap<_, _>>();
        let mut folders = HashSet::new();
        for image in &walk.images {
            if rows.remove(&image.path) == Some((image.size, image.modified_at)) && !self.full {
                continue;
            }
            let cover_id = match self.read_image(image) {
                Ok(cover_id) => cover_id,
                Err(error) => {
                    self.scanner
                        .add_error(image.path.clone(), error.to_string());
                    None
                }
            };
            self.database.execute(
                "INSERT OR REPLACE INTO images (path, size, modified_at, cover_id) VALUES (?, ?, ?, ?)",
                (image.path.clone(), image.size, image.modified_at, cover_id),
            )?;
            folders.insert(parent(&image.path).to_string());
            self.set_unfinished(true)?;
        }
        for path in rows.into_keys().filter(|path| !walk.is_unreadable(path)) {
            folders.insert(parent(&path).to_string());
            self.database
                .execute("DELETE FROM images WHERE path = ?", path)?;
        }
        for folder in &folders {
            changes.albums.extend(all::<Uuid>(
                self.database,
                "SELECT DISTINCT album_id FROM tracks WHERE path >= ? AND path < ?",
                folder_range(folder),
            )?);
        }
        Ok(!folders.is_empty())
    }

    fn read_image(&self, image: &File) -> Result<Option<String>> {
        if image.size > MAX_FILE_SIZE as i64 {
            bail!("image is larger than {} MB", MAX_FILE_SIZE / 1024 / 1024);
        }
        let id = self
            .covers
            .store(&fs::read(self.music_path.join(&image.path))?)?;
        id.map(Some)
            .context("not a JPEG, PNG or WebP image that can be a cover")
    }
}

/// The folder of a path, empty for the music folder itself
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

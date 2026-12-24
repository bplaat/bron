/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Keeps the files of pinned items in the music folder, see architecture.md of the server.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use anyhow::{Result, anyhow, bail};
use bassiemusic_shared::database::{all, change, find, id_literals, save};
use bassiemusic_shared::models::{ItemType, Track};
use bassiemusic_shared::scanner::AUDIO_EXTENSIONS;
use bassiemusic_shared::text::is_safe_path;
use small_http::{Method, Status};
use uuid::Uuid;

use crate::desktop::Desktop;
use crate::server::ServerError;

pub(crate) const MAX_DOWNLOADS: usize = 2;

// MARK: Downloads
#[derive(Default)]
struct State {
    /// Whether the music folder was scanned, before that every file looks new
    scanned: bool,
    /// Whether the music folder can't be written, until the next sync
    stopped: bool,
    /// Whether the pins or playlists changed, so that files may have to be deleted
    changed: bool,
    /// The bytes that are downloaded of the running downloads
    active: HashMap<Uuid, i64>,
    /// Tracks that are tried again after the next sync
    failed: HashSet<Uuid>,
    error: Option<String>,
    /// Goes up when there can be something to do
    version: u64,
    /// Goes up to stop the running downloads
    generation: u64,
}

/// The state of the threads that download
#[derive(Default)]
pub(crate) struct Downloads {
    state: Mutex<State>,
    wake: Condvar,
}

impl Downloads {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        change(&mut state);
        state.version += 1;
        self.wake.notify_all();
    }

    /// Downloading waits until the music folder was scanned
    pub(crate) fn set_scanned(&self, scanned: bool) {
        self.update(|state| state.scanned = scanned);
    }

    /// The pins or what is in them changed
    pub(crate) fn changed(&self) {
        self.update(|state| state.changed = true);
    }

    /// Try everything again
    pub(crate) fn resume(&self) {
        self.update(|state| {
            state.stopped = false;
            state.failed.clear();
            state.error = None;
        });
    }

    /// Stop the running downloads, what is still pinned continues later
    pub(crate) fn cancel(&self) {
        self.update(|state| state.generation += 1);
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    fn generation(&self) -> u64 {
        self.lock().generation
    }
}

// MARK: Progress
/// How much of the pinned music is on this computer
pub(crate) struct Progress {
    pub downloaded_files: i64,
    pub total_files: i64,
    pub downloaded_bytes: i64,
    pub total_bytes: i64,
}

/// The condition for the tracks `t` that are in a pinned item
fn pinned() -> String {
    let pins = |item_type: ItemType| {
        let item_type = item_type as i64;
        format!("SELECT item_id FROM pins WHERE item_type = {item_type}")
    };
    let library = pins(ItemType::Library);
    let albums = pins(ItemType::Album);
    let artists = pins(ItemType::Artist);
    let playlists = pins(ItemType::Playlist);
    format!(
        "(EXISTS ({library}) OR t.album_id IN ({albums})
            OR t.album_id IN (SELECT album_id FROM album_artists WHERE artist_id IN ({artists}))
            OR t.id IN (SELECT track_id FROM track_artists WHERE artist_id IN ({artists}))
            OR t.id IN (SELECT track_id FROM playlist_tracks WHERE playlist_id IN ({playlists})))"
    )
}

// MARK: Threads
/// Why a download did not finish
enum Stop {
    /// It continues later
    Pause,
    /// Nothing can be downloaded now
    Disk(anyhow::Error),
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for Stop {
    fn from(error: anyhow::Error) -> Self {
        match error.downcast_ref::<ServerError>() {
            Some(ServerError::Status(_)) | None => Self::Failed(error),
            Some(_) => Self::Pause,
        }
    }
}

impl From<ServerError> for Stop {
    fn from(error: ServerError) -> Self {
        anyhow::Error::from(error).into()
    }
}

/// Errors of the music folder
impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                Self::Disk(anyhow!("There is not enough free space for the downloads"))
            }
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                Self::Disk(anyhow!("The music folder can't be written: {error}"))
            }
            _ => Self::Failed(error.into()),
        }
    }
}

/// A track to download
struct Download {
    track_id: Uuid,
    file_name: String,
    size: i64,
    generation: u64,
}

impl Desktop {
    /// Download as long as the app runs
    pub(crate) fn run_downloads(&self) {
        loop {
            let version = self.downloads.lock().version;
            if !self.download_next() {
                let mut state = self.downloads.lock();
                while state.version == version {
                    state = self
                        .downloads
                        .wake
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }

    /// Delete what is not pinned anymore and download one track, returns whether there was one
    pub(crate) fn download_next(&self) -> bool {
        let changed = {
            let mut state = self.downloads.lock();
            state.scanned && std::mem::take(&mut state.changed)
        };
        let result = if changed {
            self.delete_unpinned()
        } else {
            Ok(())
        };
        let download = match result.and_then(|()| self.take_download()) {
            Ok(Some(download)) => download,
            Ok(None) => return false,
            Err(error) => {
                log::error!("Can't update the downloads: {error:#}");
                return false;
            }
        };
        let result = self.download(&download);
        self.downloads.update(|state| {
            state.active.remove(&download.track_id);
            let error = match result {
                Ok(()) => return,
                Err(Stop::Pause) => {
                    // Its part has to be deleted when it is not wanted anymore
                    state.changed |= state.generation != download.generation;
                    return;
                }
                Err(Stop::Disk(error)) => {
                    state.stopped = true;
                    error
                }
                Err(Stop::Failed(error)) => {
                    state.failed.insert(download.track_id);
                    anyhow!("Can't download {}: {error:#}", download.file_name)
                }
            };
            log::warn!("{error:#}");
            state.error = Some(error.to_string());
        });
        true
    }

    fn take_download(&self) -> Result<Option<Download>> {
        let mut state = self.downloads.lock();
        if !state.scanned || state.stopped || !self.library.is_remote_online() {
            return Ok(None);
        }
        let skipped = id_literals(state.active.keys().chain(&state.failed).copied());
        let pinned = pinned();
        let download = self.library.database.query_first::<(Uuid, String, i64)>(format!(
                "SELECT t.id, f.file_name, f.size FROM tracks t JOIN remote_files f ON f.track_id = t.id
                    WHERE t.remote = 1 AND t.catalog = 0 AND t.path IS NULL AND t.missing_at IS NULL AND {pinned}
                        AND t.id NOT IN ({skipped})
                    ORDER BY t.album_id, t.disc, t.track LIMIT 1"
            ),
            (),
        )?;
        Ok(download.map(|(track_id, file_name, size)| {
            state.active.insert(track_id, 0);
            Download {
                track_id,
                file_name,
                size,
                generation: state.generation,
            }
        }))
    }

    /// How much of the pinned music is on this computer
    pub(crate) fn download_progress(&self) -> Result<Progress> {
        let active_bytes = self.downloads.lock().active.values().sum::<i64>();
        let pinned = pinned();
        let (total_files, downloaded_files, total_bytes, downloaded_bytes) =
            self.library.database.query_some::<(i64, i64, i64, i64)>(
                format!(
                    "SELECT COUNT(*), COUNT(t.path), COALESCE(SUM(t.size), 0),
                        COALESCE(SUM(IIF(t.path IS NULL, 0, t.size)), 0)
                        FROM tracks t WHERE t.remote = 1 AND t.missing_at IS NULL
                            AND (t.path IS NULL AND t.catalog = 0 OR t.downloaded = 1) AND {pinned}"
                ),
                (),
            )?;
        Ok(Progress {
            downloaded_files,
            total_files,
            downloaded_bytes: (downloaded_bytes + active_bytes).min(total_bytes),
            total_bytes,
        })
    }

    // MARK: Downloading
    fn download(&self, download: &Download) -> Result<(), Stop> {
        let folder = self.library.music_path();
        // It can be on a drive that is not connected
        if !folder.is_dir() {
            let folder = folder.display();
            return Err(Stop::Disk(anyhow!("The music folder {folder} is gone")));
        }
        let path = checked_path(&folder, &download.file_name)?;
        let target_folder = path.parent().unwrap_or(&folder);
        fs::create_dir_all(target_folder)?;
        let part_path = target_folder.join(format!(".{}.part", download.track_id));

        let mut has_part = self.can_resume(download, &part_path)?;
        while !self.download_part(download, &part_path, has_part)? {
            // The server can't continue with it
            has_part = false;
        }

        // A scan must not find the file before it is known here
        {
            let _paused = self.library.scanner.pause();
            if self.downloads.generation() != download.generation {
                return Err(Stop::Pause);
            }
            let path = place_file(&part_path, &path)?;
            self.save_download(download, &folder, &path)?;
        }
        if let Err(error) = self.load_covers(download.track_id) {
            log::info!("Can't load the covers of {}: {error:#}", download.file_name);
        }
        Ok(())
    }

    /// Whether there is a part to continue, the one of another file name is deleted
    fn can_resume(&self, download: &Download, part_path: &Path) -> Result<bool> {
        let old = self.library.database.query_first::<String>(
            "SELECT path FROM parts WHERE track_id = ?",
            download.track_id,
        )?;
        Ok(match old {
            Some(old) if Path::new(&old) == part_path => part_path.is_file(),
            Some(old) => {
                delete_part(Path::new(&old));
                false
            }
            None => false,
        })
    }

    /// Download the file or what is missing of it. Returns false when it can't be continued.
    fn download_part(
        &self,
        download: &Download,
        part_path: &Path,
        has_part: bool,
    ) -> Result<bool, Stop> {
        let db = &self.library.database;
        let mut position = 0;
        let mut etag = None;
        if has_part {
            position = fs::metadata(part_path)?.len() as i64;
            etag = db
                .query_first::<Option<String>>(
                    "SELECT etag FROM parts WHERE track_id = ?",
                    download.track_id,
                )
                .map_err(anyhow::Error::from)?
                .flatten();
            // Without a version the rest can be of another file
            if etag.is_none() || position > download.size {
                return Ok(false);
            }
        }
        let is_complete = has_part && position == download.size;
        if !is_complete {
            let range = format!("bytes={position}-");
            let mut headers = Vec::new();
            if let Some(etag) = &etag {
                headers.extend([("Range", range.as_str()), ("If-Range", etag)]);
            }
            let path = format!("/api/tracks/{}/file", download.track_id);
            let mut res = self.server.fetch(Method::Get, &path, &headers, None)?;
            match res.status {
                Status::PartialContent if has_part => {
                    let expected = format!("bytes {position}-");
                    let range = res.headers.get("Content-Range").unwrap_or_default();
                    if !range.starts_with(&expected) {
                        return Ok(false);
                    }
                }
                Status::Ok => position = 0,
                Status::RangeNotSatisfiable if has_part => return Ok(false),
                status => return Err(ServerError::Status(status).into()),
            }
            if position == 0 {
                let part_path = part_path.display().to_string();
                let etag = res.headers.get("ETag").filter(|etag| etag.starts_with('"'));
                db.execute(
                    "INSERT OR REPLACE INTO parts (track_id, path, etag) VALUES (?, ?, ?)",
                    (download.track_id, part_path, etag.map(ToString::to_string)),
                )
                .map_err(anyhow::Error::from)?;
            }
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(position == 0)
                .append(position > 0)
                .open(part_path)?;
            position = self.copy(download, position, &mut res, &mut file)?;
        }
        if position != download.size {
            self.delete_parts(Some(download.track_id))?;
            return Err(Stop::Failed(anyhow!("The file on the server changed")));
        }
        Ok(true)
    }

    /// Write the body of a response, returns the size of the file
    fn copy(
        &self,
        download: &Download,
        mut position: i64,
        body: &mut impl Read,
        file: &mut File,
    ) -> Result<i64, Stop> {
        let mut buffer = vec![0; 64 * 1024];
        while position <= download.size {
            {
                let mut state = self.downloads.lock();
                if state.generation != download.generation {
                    return Err(Stop::Pause);
                }
                state.active.insert(download.track_id, position);
            }
            let len = match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(len) => len,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => {
                    log::info!("Lost the connection with the server: {error}");
                    self.server.set_offline();
                    return Err(Stop::Pause);
                }
            };
            file.write_all(&buffer[..len])?;
            position += len as i64;
        }
        Ok(position)
    }

    fn save_download(&self, download: &Download, folder: &Path, path: &Path) -> Result<()> {
        let metadata = fs::metadata(path)?;
        let relative = path.strip_prefix(folder)?.components();
        let relative = relative
            .map(|name| name.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        change(&self.library.database, |db, revisions| {
            db.execute("DELETE FROM parts WHERE track_id = ?", download.track_id)?;
            let Some(track) = find::<Track>(db, download.track_id)? else {
                return Ok(());
            };
            let row = Track {
                path: Some(relative),
                size: metadata.len() as i64,
                modified_at: modified_at(&metadata),
                downloaded: true,
                ..track
            };
            save(db, revisions, row, false)
        })
    }

    /// Get the covers that belong to a downloaded track, so that they are also there offline
    fn load_covers(&self, track_id: Uuid) -> Result<()> {
        for cover_id in all::<String>(
            &self.library.database,
            "SELECT cover_id FROM tracks WHERE id = ?1 AND cover_id IS NOT NULL
                UNION SELECT a.cover_id FROM albums a JOIN tracks t ON t.album_id = a.id
                    WHERE t.id = ?1 AND a.cover_id IS NOT NULL
                UNION SELECT a.cover_id FROM artists a JOIN track_artists l ON l.artist_id = a.id
                    WHERE l.track_id = ?1 AND a.cover_id IS NOT NULL
                UNION SELECT a.cover_id FROM artists a JOIN album_artists l ON l.artist_id = a.id
                    JOIN tracks t ON t.album_id = l.album_id WHERE t.id = ?1 AND a.cover_id IS NOT NULL",
            track_id,
        )? {
            self.server.load_cover(&cover_id)?;
        }
        Ok(())
    }

    // MARK: Deleting
    /// Delete the downloaded files and parts that are not pinned anymore
    fn delete_unpinned(&self) -> Result<()> {
        let folder = self.library.music_path();
        if !folder.is_dir() {
            return Ok(());
        }
        let db = &self.library.database;
        let _paused = self.library.scanner.pause();
        let pinned = pinned();
        for track in all::<Track>(
            db,
            format!(
                "SELECT {} FROM tracks t WHERE t.downloaded = 1 AND NOT {pinned}",
                Track::columns()
            ),
            (),
        )? {
            let is_gone = match delete_file(&folder, &track) {
                Ok(is_gone) => is_gone,
                // It can be in use, the next sync tries it again
                Err(error) => {
                    log::warn!("Can't delete {:?}: {error}", track.path);
                    continue;
                }
            };
            let row = Track {
                path: track.path.clone().filter(|_| !is_gone),
                downloaded: false,
                ..track
            };
            change(db, |db, revisions| save(db, revisions, row, false))?;
        }
        for track_id in all::<Uuid>(
            db,
            format!(
                "SELECT track_id FROM parts WHERE track_id NOT IN
                    (SELECT t.id FROM tracks t WHERE t.remote = 1 AND {pinned})"
            ),
            (),
        )? {
            self.delete_parts(Some(track_id))?;
        }
        Ok(())
    }

    /// Delete the part of a track, or all of them
    pub(crate) fn delete_parts(&self, track_id: Option<Uuid>) -> Result<()> {
        let db = &self.library.database;
        for (id, path) in all::<(Uuid, String)>(
            db,
            "SELECT track_id, path FROM parts WHERE ?1 IS NULL OR track_id = ?1",
            track_id,
        )? {
            delete_part(Path::new(&path));
            db.execute("DELETE FROM parts WHERE track_id = ?", id)?;
        }
        Ok(())
    }
}

// MARK: Files
/// The path of a file in the music folder. The name comes from the server, so it is not trusted.
fn checked_path(folder: &Path, file_name: &str) -> Result<PathBuf> {
    let is_music = file_name.rsplit_once('.').is_some_and(|(_, extension)| {
        AUDIO_EXTENSIONS
            .iter()
            .any(|other| extension.eq_ignore_ascii_case(other))
    });
    if !is_music || !is_safe_path(file_name) {
        bail!("The server gave a file name that is not valid");
    }
    Ok(folder.join(file_name))
}

/// Move a finished part to its path, or to one with a number when there already is a file
fn place_file(part_path: &Path, path: &Path) -> io::Result<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let mut target = path.to_path_buf();
    for number in 2.. {
        // Creating it first is the only way to never overwrite a file on every system
        match File::create_new(&target) {
            Ok(_) => break,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                target = path.with_file_name(format!("{stem} ({number}).{extension}"));
            }
            Err(error) => return Err(error),
        }
    }
    if let Err(error) = fs::rename(part_path, &target) {
        _ = fs::remove_file(&target);
        return Err(error);
    }
    Ok(target)
}

/// Delete a file that was downloaded and the folders that are empty after it. Returns false when
/// the user changed it, then it stays.
pub(crate) fn delete_file(folder: &Path, track: &Track) -> io::Result<bool> {
    let Some(path) = track.path.as_ref().map(|path| folder.join(path)) else {
        return Ok(true);
    };
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    if !metadata.is_file()
        || (metadata.len() as i64, modified_at(&metadata)) != (track.size, track.modified_at)
    {
        return Ok(false);
    }
    fs::remove_file(&path)?;
    delete_empty_folders(folder, &path);
    Ok(true)
}

fn delete_empty_folders(folder: &Path, path: &Path) {
    for parent in path.ancestors().skip(1) {
        // This fails for a folder with something in it
        if parent == folder || !parent.starts_with(folder) || fs::remove_dir(parent).is_err() {
            break;
        }
    }
}

fn delete_part(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != ErrorKind::NotFound
    {
        log::warn!("Can't delete {}: {error}", path.display());
    }
}

/// The modified time of a file like the scanner saves it
fn modified_at(metadata: &Metadata) -> i64 {
    let modified = metadata.modified().ok();
    modified
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |modified| modified.as_millis() as i64)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_checked_path() {
        let folder = Path::new("music");
        assert_eq!(
            checked_path(folder, "Artist/Album/01 - One.M4A").unwrap(),
            Path::new("music/Artist/Album/01 - One.M4A")
        );
        for name in [
            "",
            "one",
            "../one.mp3",
            "/one.mp3",
            "C:\\one.mp3",
            "a/../../one.mp3",
            "NUL.mp3",
            "one.exe",
            ".one.mp3",
            "mp3",
        ] {
            assert!(checked_path(folder, name).is_err(), "{name}");
        }
    }

    #[test]
    fn test_place_file_never_overwrites() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.b.mp3");
        fs::write(&path, "user").unwrap();
        for name in ["a.b (2).mp3", "a.b (3).mp3"] {
            let part = folder.path().join(".part");
            fs::write(&part, "new").unwrap();
            assert_eq!(place_file(&part, &path).unwrap(), folder.path().join(name));
            assert!(!part.exists());
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "user");
    }
}

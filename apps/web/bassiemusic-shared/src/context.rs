/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! What the requests of the library share.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use anyhow::Result;
use bsql::Connection;
use uuid::Uuid;

use crate::covers::Covers;
use crate::database::all;
use crate::library::{self, Changes};
use crate::metadata::Metadata;
use crate::scanner::{self, Scanner};

// MARK: User
/// Whose likes, plays and playlists a request is about
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct User {
    /// Id of the user
    pub id: Uuid,
    /// Whether the user can manage the library
    pub is_admin: bool,
}

// MARK: Context
/// The context of a request
#[derive(Clone)]
pub struct Context {
    /// The database
    pub database: Connection,
    /// The covers in the data folder
    pub covers: Arc<Covers>,
    /// The scanner of the music folder
    pub scanner: Arc<Scanner>,
    /// Looks up the photos and releases of the artists
    pub metadata: Arc<Metadata>,
    /// The user of the request
    pub user: User,
    /// The SQL expression for the name of the owner of the playlist `p`
    pub playlist_owner: &'static str,
    /// Whether the tracks that are only on a connected server can be played now
    remote_online: Arc<AtomicBool>,
    music_path: Arc<RwLock<PathBuf>>,
}

impl Context {
    /// A context with the database of [`crate::database::open`], a folder with music files and a
    /// folder for the covers
    pub fn new(database: Connection, music_path: PathBuf, data_path: &Path) -> Self {
        Self {
            database,
            covers: Arc::new(Covers::new(data_path.join("covers"))),
            scanner: Arc::default(),
            metadata: Arc::default(),
            user: User {
                id: Uuid::nil(),
                is_admin: false,
            },
            playlist_owner: "''",
            remote_online: Arc::default(),
            music_path: Arc::new(RwLock::new(music_path)),
        }
    }

    /// The folder with the music files
    pub fn music_path(&self) -> PathBuf {
        self.music_path
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Use another folder with music files from the next scan
    pub fn set_music_path(&self, path: PathBuf) {
        *self
            .music_path
            .write()
            .unwrap_or_else(PoisonError::into_inner) = path;
    }

    /// Whether the tracks that are only on a connected server can be played now
    pub fn is_remote_online(&self) -> bool {
        self.remote_online.load(Ordering::Relaxed)
    }

    /// Tell whether the connected server can be reached
    pub fn set_remote_online(&self, online: bool) {
        self.remote_online.store(online, Ordering::Relaxed);
    }

    /// Scan the music folder, see [`Scanner::scan`]
    pub fn scan(&self, full: bool) -> Result<()> {
        self.scanner
            .scan(&self.database, &self.covers, &self.music_path(), full)
    }

    /// Look up the photos and releases of the new artists, see [`Metadata::sync`]
    pub fn sync_metadata(&self) -> Result<()> {
        self.metadata
            .sync(&self.database, &self.covers, &self.scanner)
    }

    /// Delete the tracks of which the file is gone, with their user data
    pub fn forget_missing(&self) -> Result<()> {
        library::forget_missing(&self.database)?;
        scanner::refresh_artists(&self.database)
    }

    /// Delete the catalog tracks with their user data, the next sync looks them up again
    pub fn forget_catalog(&self) -> Result<()> {
        let _paused = self.scanner.pause();
        let mut changes = Changes::default();
        changes.albums.extend(all::<Uuid>(
            &self.database,
            "SELECT DISTINCT album_id FROM tracks WHERE catalog = 1 AND remote = 0",
            (),
        )?);
        library::forget_catalog(&self.database)?;
        scanner::refresh_albums(&self.database, &changes)?;
        scanner::refresh_artists(&self.database)
    }
}

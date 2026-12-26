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
use crate::library;
use crate::scanner::Scanner;
use crate::spotify::Spotify;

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
    /// Finds photos of the artists
    pub spotify: Arc<Spotify>,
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
            spotify: Arc::default(),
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

    /// Scan the music folder, see [`Scanner::scan`], then look up the photos of new artists
    pub fn scan(&self, full: bool) -> Result<()> {
        self.scanner
            .scan(&self.database, &self.covers, &self.music_path(), full)?;
        self.spotify
            .find_artist_images(&self.database, &self.covers)
    }

    /// Delete the tracks of which the file is gone, with their user data
    pub fn forget_missing(&self) -> Result<()> {
        library::forget_missing(&self.database)?;
        crate::scanner::refresh_artists(&self.database)
    }
}

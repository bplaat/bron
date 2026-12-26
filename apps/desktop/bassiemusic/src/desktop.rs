/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The app without its window: the shared library on this computer, and what keeps it the same as
//! the server of the user.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{io, thread};

use anyhow::Result;
use bassiemusic_shared::api;
use bassiemusic_shared::context::{Context, User};
use bassiemusic_shared::database::{change, find};
use bassiemusic_shared::models::{Album, Artist, ItemType};
use bassiemusic_shared::user_data::find_playlist;
use bsql::Connection;
use jiff::Timestamp;
use uuid::Uuid;

use crate::downloads::Downloads;
use crate::oidc::OidcLogins;
use crate::secrets::Secrets;
use crate::server::Server;
use crate::settings::{self, LAST_SYNC_AT, MUSIC_PATH};
use crate::sync::Sync;

/// The tables of the shared library with those of this app
pub(crate) const TABLES: &str = concat!(
    include_str!("../../../web/bassiemusic/shared/src/tables.sql"),
    include_str!("tables.sql")
);

const SCAN_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// What the app needs from the system
pub(crate) struct Options {
    /// Folder for the covers
    pub data_path: PathBuf,
    /// Music folder when the user did not pick one
    pub music_path: PathBuf,
    pub secrets: Box<dyn Secrets>,
    /// Asks the user for a folder, which then goes to [`Desktop::use_folder`]
    pub pick_folder: Box<dyn Fn() + Send + std::marker::Sync>,
    /// Opens a page in the browser
    pub open_url: Box<dyn Fn(String) + Send + std::marker::Sync>,
}

// MARK: Desktop
pub(crate) struct Desktop {
    pub library: Context,
    pub server: Server,
    pub sync: Sync,
    pub downloads: Downloads,
    pub oidc: OidcLogins,
    /// The keyring of the system
    pub secrets: Arc<dyn Secrets>,
    pick_folder: Box<dyn Fn() + Send + std::marker::Sync>,
    pub open_url: Box<dyn Fn(String) + Send + std::marker::Sync>,
}

impl Desktop {
    /// Prepare the app with a database that has the [`TABLES`]
    pub(crate) fn new(database: Connection, options: Options) -> Result<Self> {
        let music_path = settings::get(&database, MUSIC_PATH)?.unwrap_or(options.music_path);
        let mut library = Context::new(database, music_path, &options.data_path);
        // The only user, everything on this computer is of them
        library.user = User {
            id: Uuid::nil(),
            is_admin: true,
        };
        let secrets: Arc<dyn Secrets> = Arc::from(options.secrets);
        let desktop = Self {
            server: Server::new(library.clone(), secrets.clone())?,
            library,
            sync: Sync::default(),
            downloads: Downloads::default(),
            oidc: OidcLogins::default(),
            secrets,
            pick_folder: options.pick_folder,
            open_url: options.open_url,
        };
        desktop.load_spotify()?;
        Ok(desktop)
    }

    // MARK: Background
    /// Start scanning, syncing and downloading
    pub(crate) fn start(self: &Arc<Self>) -> io::Result<()> {
        let desktop = self.clone();
        spawn("scan", move || {
            loop {
                desktop.scan();
                thread::sleep(SCAN_INTERVAL);
            }
        })?;
        let desktop = self.clone();
        spawn("sync", move || desktop.run_sync())?;
        for _ in 0..crate::downloads::MAX_DOWNLOADS {
            let desktop = self.clone();
            spawn("download", move || desktop.run_downloads())?;
        }
        Ok(())
    }

    /// Scan the music folder, music that is already there does not have to be downloaded
    pub(crate) fn scan(&self) {
        match self.library.scan(false) {
            // Another scan can be running, then wait for that one
            Ok(()) => drop(self.library.scanner.pause()),
            Err(error) => log::warn!("Scan failed: {error:#}"),
        }
        self.downloads.set_scanned(true);
    }

    // MARK: State
    /// What the settings page shows
    pub(crate) fn state(&self) -> Result<api::DesktopResponse> {
        let db = &self.library.database;
        let progress = self.download_progress()?;
        Ok(api::DesktopResponse {
            folder: self.library.music_path().display().to_string(),
            spotify_client_id: self.library.spotify.client_id(),
            server: self.server.account().map(|account| api::DesktopServer {
                online: self.library.is_remote_online(),
                logged_in: account.token.is_some(),
                url: account.url,
                email: account.email,
            }),
            syncing: self.sync.is_running(),
            downloaded_files: progress.downloaded_files,
            total_downloads: progress.total_files,
            downloaded_bytes: progress.downloaded_bytes,
            total_bytes: progress.total_bytes,
            last_sync_at: settings::get::<Timestamp>(db, LAST_SYNC_AT)?,
            library_pinned: is_pinned(db, ItemType::Library, Uuid::nil())?,
            oidc_login: self.oidc.status(),
            error: self.sync.error().or_else(|| self.downloads.error()),
        })
    }

    // MARK: Folder
    /// Let the user pick another music folder
    pub(crate) fn pick_folder(&self) {
        (self.pick_folder)();
    }

    /// Use the folder that the user picked and scan it
    pub(crate) fn use_folder(self: &Arc<Self>, path: PathBuf) -> io::Result<()> {
        if path == self.library.music_path() {
            return Ok(());
        }
        let desktop = self.clone();
        spawn("scan", move || match desktop.set_folder(path) {
            Ok(()) => desktop.scan(),
            Err(error) => log::error!("Can't use the folder: {error:#}"),
        })
    }

    /// Use another music folder. The files in the old one stay there, and the tracks get their
    /// file back when the scan finds it in the new folder.
    pub(crate) fn set_folder(&self, path: PathBuf) -> Result<()> {
        let db = &self.library.database;
        settings::set(db, MUSIC_PATH, Some(path.display()))?;
        self.library.set_music_path(path);
        self.downloads.set_scanned(false);
        self.downloads.cancel();
        let _paused = loop {
            // A scan that has to wait would still scan the old folder
            let paused = self.library.scanner.pause();
            if !self.library.scanner.status().scanning {
                break paused;
            }
            drop(paused);
            thread::sleep(Duration::from_millis(10));
        };
        self.delete_parts(None)?;
        change(db, |db, revisions| {
            db.execute(
                "UPDATE tracks SET missing_at = IIF(remote, NULL, COALESCE(missing_at, ?)),
                    path = IIF(remote, NULL, path), downloaded = 0, revision = ? WHERE path IS NOT NULL",
                (revisions.now, revisions.next()),
            )?;
            db.execute("DELETE FROM images", ())?;
            Ok(())
        })
    }

    // MARK: Pins
    /// Keep an item offline or stop doing that, returns whether the item exists
    pub(crate) fn set_pinned(&self, item_type: ItemType, id: Uuid, pinned: bool) -> Result<bool> {
        let db = &self.library.database;
        if pinned {
            let exists = match item_type {
                ItemType::Artist => find::<Artist>(db, id)?.is_some(),
                ItemType::Album => find::<Album>(db, id)?.is_some(),
                ItemType::Playlist => find_playlist(db, id)?.is_some(),
                ItemType::Library => true,
                ItemType::Track => false,
            };
            if !exists {
                return Ok(false);
            }
            db.execute(
                "INSERT INTO pins (item_type, item_id, created_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
                (item_type, id, Timestamp::now()),
            )?;
            self.downloads.resume();
        } else {
            db.execute(
                "DELETE FROM pins WHERE item_type = ? AND item_id = ?",
                (item_type, id),
            )?;
            self.downloads.changed();
        }
        Ok(true)
    }
}

fn is_pinned(db: &Connection, item_type: ItemType, id: Uuid) -> Result<bool> {
    Ok(db.query_some(
        "SELECT EXISTS (SELECT 1 FROM pins WHERE item_type = ? AND item_id = ?)",
        (item_type, id),
    )?)
}

/// Start a thread that runs as long as the app
pub(crate) fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new().name(name.to_string()).spawn(run)?;
    Ok(())
}

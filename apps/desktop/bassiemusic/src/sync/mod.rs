/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Keeps the library and user data the same as those of the server, see architecture.md of the
//! server.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use jiff::Timestamp;
use small_http::Method;

use crate::desktop::Desktop;
use crate::server::{Account, ServerError};
use crate::settings::{self, LAST_SYNC_AT, SYNC_STATE};

mod library;
mod user_data;

const INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How often to look whether the server is back
const OFFLINE_INTERVAL: Duration = Duration::from_secs(30);
/// Changes in this time after each other are sent together
const CHANGE_DELAY: Duration = Duration::from_secs(3);

// MARK: Sync
#[derive(Default)]
struct State {
    requested: bool,
    changed_at: Option<Instant>,
    running: bool,
    error: Option<String>,
}

/// When to sync, and how the last one went
#[derive(Default)]
pub(crate) struct Sync {
    state: Mutex<State>,
    wake: Condvar,
    /// Held while the account and everything that was synced with it are used
    account: Mutex<()>,
}

impl Sync {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sync now
    pub(crate) fn request(&self) {
        self.lock().requested = true;
        self.wake.notify_all();
    }

    /// Sync soon, as the user changed something
    pub(crate) fn changed(&self) {
        self.lock().changed_at = Some(Instant::now());
        self.wake.notify_all();
    }

    pub(crate) fn is_running(&self) -> bool {
        let state = self.lock();
        state.requested || state.running
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    fn wait(&self, interval: Duration) {
        let next = Instant::now() + interval;
        let mut state = self.lock();
        while !state.requested {
            let due = state
                .changed_at
                .map_or(next, |changed_at| next.min(changed_at + CHANGE_DELAY));
            let Some(time) = due.checked_duration_since(Instant::now()) else {
                break;
            };
            (state, _) = self
                .wake
                .wait_timeout(state, time)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Desktop {
    /// Sync as long as the app runs
    pub(crate) fn run_sync(&self) {
        loop {
            // The status is about all of the sync, also when its answer was not asked for
            self.start_sync();
            let interval = if self.library.is_remote_online() || !self.server.is_logged_in() {
                INTERVAL
            } else {
                OFFLINE_INTERVAL
            };
            self.sync.wait(interval);
        }
    }

    /// Sync and remember how it went
    pub(crate) fn start_sync(&self) {
        {
            let mut state = self.sync.lock();
            state.requested = false;
            state.changed_at = None;
            state.running = true;
        }
        let result = self.sync_now();
        // The state of the server already tells that it is offline or needs a new login
        let error = result
            .err()
            .filter(|error| {
                !matches!(
                    error.downcast_ref(),
                    Some(ServerError::Unreachable | ServerError::LoggedOut)
                )
            })
            .map(|error| {
                log::error!("Sync failed: {error:#}");
                error.to_string()
            });
        let mut state = self.sync.lock();
        state.running = false;
        state.error = error;
    }

    fn lock_account(&self) -> MutexGuard<'_, ()> {
        self.sync
            .account
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Sync everything, does nothing without an account
    pub(crate) fn sync_now(&self) -> Result<()> {
        let _account = self.lock_account();
        let Some(account) = self.server.account() else {
            return Ok(());
        };
        let has_everything = self.sync_library()?;
        self.sync_user_data(account.user_id, has_everything)?;
        settings::set(&self.library.database, LAST_SYNC_AT, Some(Timestamp::now()))?;
        self.downloads.resume();
        self.downloads.changed();
        Ok(())
    }

    // MARK: Account
    /// Use a new session. Another account starts with only the local music.
    pub(crate) fn log_in(&self, account: Account) -> Result<()> {
        {
            let _account = self.lock_account();
            let is_same = self.server.account().is_some_and(|old| {
                (old.url, old.user_id) == (account.url.clone(), account.user_id)
            });
            if !is_same {
                self.forget_server()?;
            }
            self.server.set_account(Some(account))?;
        }
        self.sync.request();
        Ok(())
    }

    /// Send the last changes, end the session and delete the music that is only on the server
    pub(crate) fn log_out(&self) -> Result<()> {
        let _account = self.lock_account();
        if let Some(account) = self.server.account()
            && self.library.is_remote_online()
        {
            let result = self.sync_user_data(account.user_id, true).and_then(|()| {
                let logout = "/api/auth/logout";
                Ok(self.server.fetch(Method::Post, logout, &[], None)?)
            });
            if let Err(error) = result {
                log::warn!("Can't send the last changes: {error:#}");
            }
        }
        self.server.set_account(None)?;
        self.forget_server()
    }

    /// Only keep the music on this computer with its user data
    fn forget_server(&self) -> Result<()> {
        self.downloads.cancel();
        self.delete_parts(None)?;
        self.delete_server_music()?;
        self.library
            .database
            .execute("DELETE FROM remote_playlists", ())?;
        for key in SYNC_STATE {
            settings::set(&self.library.database, key, None::<String>)?;
        }
        self.sync.lock().error = None;
        self.downloads.resume();
        Ok(())
    }
}

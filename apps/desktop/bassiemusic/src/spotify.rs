/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Photos of the artists of the music on this computer, with the Spotify app of the user.

use std::sync::Arc;

use anyhow::Result;
use bassiemusic_shared::spotify::SpotifyCredentials;

use crate::desktop::{Desktop, spawn};
use crate::settings;

const CLIENT_ID: &str = "desktop_spotify_client_id";
const CLIENT_SECRET: &str = "desktop_spotify_client_secret";

impl Desktop {
    /// Use the saved credentials
    pub(crate) fn load_spotify(&self) -> Result<()> {
        let client_id = settings::get::<String>(&self.library.database, CLIENT_ID)?;
        let client_secret = settings::get::<String>(&self.library.database, CLIENT_SECRET)?;
        let credentials = client_id.zip(client_secret);
        self.library
            .spotify
            .set_credentials(
                credentials.map(|(client_id, client_secret)| SpotifyCredentials {
                    client_id,
                    client_secret,
                }),
            );
        Ok(())
    }

    /// Save other credentials, or none to stop, and look up the artists without a photo
    pub(crate) fn set_spotify(
        self: &Arc<Self>,
        credentials: Option<SpotifyCredentials>,
    ) -> Result<()> {
        let client_id = credentials
            .as_ref()
            .map(|credentials| &credentials.client_id);
        settings::set(&self.library.database, CLIENT_ID, client_id)?;
        let secret = credentials
            .as_ref()
            .map(|credentials| credentials.client_secret.as_str());
        settings::set(&self.library.database, CLIENT_SECRET, secret)?;
        let is_set = credentials.is_some();
        self.library.spotify.set_credentials(credentials);
        if is_set {
            let desktop = self.clone();
            spawn("spotify", move || {
                let library = &desktop.library;
                if let Err(error) = library
                    .spotify
                    .find_artist_images(&library.database, &library.covers)
                {
                    log::error!("Can't look up artist photos: {error:#}");
                }
            })?;
        }
        Ok(())
    }
}

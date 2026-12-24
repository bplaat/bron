/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! What the requests of the API share.

use std::env;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use bassiemusic_shared as shared;
use bassiemusic_shared::metadata::SpotifyCredentials;
use small_web_framework::auth::{Auth, AuthOptions, HasAuth};

use crate::TABLES;

/// How BassieMusic uses its accounts
pub const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "BassieMusic",
    oidc_login_cookie: Some("bassiemusic_oidc_login"),
    app_logins: true,
    password_reset: true,
    login_alerts: true,
};

/// The context of a request
#[derive(Clone)]
pub struct Context {
    /// The accounts, and the user of the request
    pub auth: Auth,
    /// The music library
    pub library: shared::context::Context,
}

impl Context {
    /// The library of [`library_from_env`] with the accounts for the `SERVER_ORIGIN`
    pub fn from_env() -> Result<Self> {
        let library = library_from_env()?;
        let server_origin = env::var("SERVER_ORIGIN").unwrap_or_else(|_| "*".to_string());
        let auth = Auth::from_env(AUTH_OPTIONS, library.database.clone(), server_origin)?;
        Ok(Self::new(auth, library))
    }

    /// A context with accounts in the database of the library
    pub const fn new(auth: Auth, mut library: shared::context::Context) -> Self {
        library.playlist_owner =
            "(SELECT trim(first_name || ' ' || last_name) FROM users WHERE id = p.user_id)";
        Self { auth, library }
    }
}

impl HasAuth for Context {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn auth_mut(&mut self) -> &mut Auth {
        &mut self.auth
    }
}

/// The library of the music in `MUSIC_PATH` with the database in `DATA_PATH`. It looks up the
/// photos of artists with the Spotify app of `SPOTIFY_CLIENT_ID` and `SPOTIFY_CLIENT_SECRET`, and
/// with `METADATA_SYNC` also their releases at Deezer and Spotify.
pub fn library_from_env() -> Result<shared::context::Context> {
    let data_path = small_web_framework::data_path()?;
    let database = shared::database::open(data_path.join("database.db"), TABLES)?;
    let music_path =
        env::var_os("MUSIC_PATH").map_or_else(|| PathBuf::from("music"), PathBuf::from);
    let library = shared::context::Context::new(database, music_path, &data_path);
    if let (Ok(client_id), Ok(client_secret)) = (
        env::var("SPOTIFY_CLIENT_ID"),
        env::var("SPOTIFY_CLIENT_SECRET"),
    ) {
        library
            .metadata
            .set_spotify_credentials(Some(SpotifyCredentials {
                client_id,
                client_secret,
            }));
    }
    if let Ok(value) = env::var("METADATA_SYNC") {
        let enabled = value
            .parse()
            .with_context(|| format!("invalid METADATA_SYNC: {value}"))?;
        library.metadata.set_catalog(enabled);
    }
    Ok(library)
}

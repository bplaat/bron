/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Photos of artists from Spotify, with the credentials of an app of the user at Spotify.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use bsql::Connection;
use jiff::Timestamp;
use serde::Deserialize;
use small_http::{Request, Status};
use uuid::Uuid;

use crate::covers::{Covers, MAX_FILE_SIZE};
use crate::database::all;
use crate::scanner::refresh_artists;
use crate::text::identity;

const ACCOUNTS_URL: &str = "https://accounts.spotify.com";
const API_URL: &str = "https://api.spotify.com";
/// Artists without a photo are looked up again after this time
const RETRY_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Stays below the rate limit of Spotify
const LOOKUP_INTERVAL: Duration = Duration::from_millis(200);
/// The photo nearest above the size of the largest thumbnail
const MIN_IMAGE_SIZE: u32 = 512;
/// A run stops after this many failed lookups in a row, like when Spotify can't be reached
const MAX_FAILURES: usize = 3;
/// Artists that are not one person or band
const SKIPPED_ARTISTS: &[&str] = &["Various Artists", "Unknown Artist"];

/// The credentials of an app at Spotify
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyCredentials {
    /// Client ID
    pub client_id: String,
    /// Client secret
    pub client_secret: String,
}

// MARK: Spotify
/// Looks up photos of artists, does nothing without credentials
pub struct Spotify {
    credentials: Mutex<Option<SpotifyCredentials>>,
    token: Mutex<Option<(String, Instant)>>,
    running: Mutex<()>,
    accounts_url: String,
    api_url: String,
}

impl Default for Spotify {
    fn default() -> Self {
        Self::with_urls(ACCOUNTS_URL, API_URL)
    }
}

impl Spotify {
    /// Use other addresses than those of Spotify, for tests
    pub fn with_urls(accounts_url: impl Into<String>, api_url: impl Into<String>) -> Self {
        Self {
            credentials: Mutex::default(),
            token: Mutex::default(),
            running: Mutex::default(),
            accounts_url: accounts_url.into(),
            api_url: api_url.into(),
        }
    }

    /// Use other credentials, none stops the lookups
    pub fn set_credentials(&self, credentials: Option<SpotifyCredentials>) {
        let credentials = credentials
            .filter(|credentials| !credentials.client_id.is_empty())
            .filter(|credentials| !credentials.client_secret.is_empty());
        *lock(&self.credentials) = credentials;
        *lock(&self.token) = None;
    }

    /// The client ID that is used
    pub fn client_id(&self) -> Option<String> {
        lock(&self.credentials)
            .as_ref()
            .map(|credentials| credentials.client_id.clone())
    }

    /// Find photos for the artists that were not looked up yet, skips the artists that are only on
    /// a connected server, as that server finds their photos
    pub fn find_artist_images(&self, database: &Connection, covers: &Covers) -> Result<()> {
        if lock(&self.credentials).is_none() {
            return Ok(());
        }
        // Another scan is already looking them up
        let Ok(_running) = self.running.try_lock() else {
            return Ok(());
        };
        let artists = all::<(Uuid, String)>(
            database,
            "SELECT id, name FROM artists
                WHERE (image_checked_at IS NULL OR image_id IS NULL AND image_checked_at < ?)
                AND id NOT IN (SELECT l.artist_id FROM album_artists l
                        JOIN tracks t ON t.album_id = l.album_id WHERE t.remote = 1
                    UNION SELECT l.artist_id FROM track_artists l
                        JOIN tracks t ON t.id = l.track_id WHERE t.remote = 1)
                ORDER BY sort_name",
            Timestamp::now() - RETRY_AFTER,
        )?;
        let (mut found, mut failures) = (0, 0);
        for (index, (id, name)) in artists.iter().enumerate() {
            if index > 0 {
                thread::sleep(LOOKUP_INTERVAL);
            }
            let image_id = if SKIPPED_ARTISTS.contains(&name.as_str()) {
                None
            } else {
                match self.artist_image(name) {
                    Ok(image) => {
                        failures = 0;
                        image.and_then(|image| covers.store(&image).ok().flatten())
                    }
                    Err(error) => {
                        // The artist is looked up again after the next scan
                        log::warn!("Can't look up {name:?} at Spotify: {error:#}");
                        failures += 1;
                        if failures == MAX_FAILURES {
                            break;
                        }
                        continue;
                    }
                }
            };
            found += usize::from(image_id.is_some());
            database.execute(
                "UPDATE artists SET image_id = ?, image_checked_at = ? WHERE id = ?",
                (image_id, Timestamp::now(), *id),
            )?;
        }
        if found > 0 {
            log::info!("Found {found} artist photos at Spotify");
            refresh_artists(database)?;
        }
        Ok(())
    }

    /// The photo of the artist with this name, none when Spotify does not know it
    fn artist_image(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let query =
            serde_urlencoded::to_string([("q", name), ("type", "artist"), ("limit", "10")])?;
        let res = Request::get(format!("{}/v1/search?{query}", self.api_url))
            .header("Authorization", format!("Bearer {}", self.token()?))
            .fetch()?;
        if res.status == Status::Unauthorized {
            // The token ended early, a new one is fetched the next time
            *lock(&self.token) = None;
        }
        if res.status != Status::Ok {
            bail!("search answered {}", res.status);
        }
        let results: SearchResponse = serde_json::from_slice(&res.body)?;
        let wanted = identity(&[name]);
        let Some(image) = results
            .artists
            .items
            .into_iter()
            .find(|artist| identity(&[&artist.name]) == wanted && !artist.images.is_empty())
            .and_then(|artist| best_image(artist.images))
        else {
            return Ok(None);
        };
        let res = Request::get(&image.url).fetch()?;
        if res.status != Status::Ok || res.body.len() > MAX_FILE_SIZE {
            bail!("photo answered {}", res.status);
        }
        Ok(Some(res.body))
    }

    /// An access token of the app, fetched again when it ends
    fn token(&self) -> Result<String> {
        if let Some((token, expires_at)) = &*lock(&self.token)
            && Instant::now() < *expires_at
        {
            return Ok(token.clone());
        }
        let Some(credentials) = lock(&self.credentials).clone() else {
            bail!("no credentials");
        };
        let body = serde_urlencoded::to_string([
            ("grant_type", "client_credentials"),
            ("client_id", &credentials.client_id),
            ("client_secret", &credentials.client_secret),
        ])?;
        let res = Request::post(format!("{}/api/token", self.accounts_url))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .fetch()?;
        if res.status != Status::Ok {
            bail!(
                "token answered {}, check the client ID and secret",
                res.status
            );
        }
        let token: TokenResponse = serde_json::from_slice(&res.body)?;
        // Stop a minute before the end, so a lookup does not use an ended token
        let lifetime = Duration::from_secs(token.expires_in.saturating_sub(60));
        *lock(&self.token) = Some((token.access_token.clone(), Instant::now() + lifetime));
        Ok(token.access_token)
    }
}

/// The smallest photo that is not smaller than the largest thumbnail, else the largest
fn best_image(mut images: Vec<SpotifyImage>) -> Option<SpotifyImage> {
    images.sort_by_key(|image| image.width.unwrap_or(0));
    let index = images
        .iter()
        .position(|image| image.width.unwrap_or(0) >= MIN_IMAGE_SIZE)
        .unwrap_or(images.len().checked_sub(1)?);
    Some(images.swap_remove(index))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// MARK: Responses
#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    artists: SearchArtists,
}

#[derive(Deserialize)]
struct SearchArtists {
    items: Vec<SpotifyArtist>,
}

#[derive(Deserialize)]
struct SpotifyArtist {
    name: String,
    images: Vec<SpotifyImage>,
}

#[derive(Deserialize)]
struct SpotifyImage {
    url: String,
    width: Option<u32>,
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use serde_json::json;
    use small_http::Response;

    use super::*;
    use crate::samples::cover;
    use crate::test_utils::TestLibrary;

    /// Spotify that knows Alpha, a band with another name than Beta, and counts the searches
    struct FakeSpotify {
        url: String,
        searches: Arc<AtomicUsize>,
        broken: Arc<AtomicBool>,
    }

    impl FakeSpotify {
        fn start() -> Self {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let searches = Arc::new(AtomicUsize::new(0));
            let broken = Arc::new(AtomicBool::new(false));
            let (base, count, is_broken) = (url.clone(), searches.clone(), broken.clone());
            let photo = cover([200, 40, 40]).unwrap();
            thread::spawn(move || {
                small_http::serve(listener, move |req| match req.url.path() {
                    "/api/token" if is_broken.load(Ordering::Relaxed) => {
                        Response::with_status(Status::BadRequest)
                    }
                    "/api/token" => {
                        Response::with_json(json!({ "access_token": "token", "expires_in": 3600 }))
                    }
                    "/v1/search" => {
                        count.fetch_add(1, Ordering::Relaxed);
                        let query = req.url.query().unwrap_or_default();
                        let image =
                            |size| json!({ "url": format!("{base}/photo/{size}"), "width": size });
                        let name = if query.contains("q=Alpha") {
                            "Alpha"
                        } else {
                            "Beta Band"
                        };
                        Response::with_json(json!({ "artists": { "items": [
                            { "name": name, "images": [image(640), image(160)] }
                        ] } }))
                    }
                    "/photo/640" => Response::with_body(photo.clone()),
                    _ => Response::with_status(Status::NotFound),
                });
            });
            Self {
                url,
                searches,
                broken,
            }
        }

        fn library(&self) -> TestLibrary {
            let mut library = TestLibrary::new();
            let spotify = Spotify::with_urls(&self.url, &self.url);
            spotify.set_credentials(Some(SpotifyCredentials {
                client_id: "id".to_string(),
                client_secret: "secret".to_string(),
            }));
            library.ctx.spotify = Arc::new(spotify);
            library.add_music()
        }
    }

    fn cover_id(library: &TestLibrary, name: &str) -> Option<String> {
        library
            .ctx
            .database
            .query_some(
                "SELECT cover_id FROM artists WHERE name = ?",
                name.to_string(),
            )
            .unwrap()
    }

    #[test]
    fn test_artists_get_their_photo_once() {
        let spotify = FakeSpotify::start();
        let library = spotify.library();
        let photo = cover_id(&library, "Alpha").unwrap();
        assert!(library.ctx.covers.open(&photo, None).unwrap().is_some());
        // Another artist with a name that looks like it is not used
        assert_eq!(cover_id(&library, "Beta"), None);
        assert_eq!(
            library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NOT NULL"),
            2
        );
        assert_eq!(spotify.searches.load(Ordering::Relaxed), 2);

        // The next scans don't look them up again and keep the photo
        library.write_track("Alpha/3.mp3", "Alpha", "First", 3, "Four");
        library.scan();
        assert_eq!(spotify.searches.load(Ordering::Relaxed), 2);
        assert_eq!(cover_id(&library, "Alpha"), Some(photo));
    }

    #[test]
    fn test_failed_lookups_are_tried_again() {
        let spotify = FakeSpotify::start();
        spotify.broken.store(true, Ordering::Relaxed);
        let library = spotify.library();
        assert_eq!(cover_id(&library, "Alpha"), None);
        assert_eq!(
            library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NULL"),
            2
        );
        spotify.broken.store(false, Ordering::Relaxed);
        library.scan();
        assert!(cover_id(&library, "Alpha").is_some());
    }

    #[test]
    fn test_nothing_is_looked_up_without_credentials() {
        let spotify = FakeSpotify::start();
        let mut library = TestLibrary::new();
        library.ctx.spotify = Arc::new(Spotify::with_urls(&spotify.url, &spotify.url));
        let library = library.add_music();
        assert_eq!(spotify.searches.load(Ordering::Relaxed), 0);
        assert_eq!(
            library.count("SELECT COUNT(*) FROM artists WHERE image_checked_at IS NULL"),
            2
        );
    }

    #[test]
    fn test_best_image() {
        let image = |width| SpotifyImage {
            url: String::new(),
            width: Some(width),
        };
        let width = |images| best_image(images).map(|image: SpotifyImage| image.width);
        assert_eq!(
            width(vec![image(640), image(320), image(1000)]),
            Some(Some(640))
        );
        assert_eq!(width(vec![image(160), image(320)]), Some(Some(320)));
        assert_eq!(width(Vec::new()), None);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The catalog of Spotify, with the credentials of an app of the user at Spotify.

use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use small_http::{Request, Status};

use crate::metadata::{
    SearchResult, Source, SourceAlbum, SourceArtist, SourceTrack, Throttle, TrackQuery, best_match,
    lock,
};
use crate::models::AlbumKind;
use crate::text::identity;

pub(super) const ACCOUNTS_URL: &str = "https://accounts.spotify.com";
pub(super) const API_URL: &str = "https://api.spotify.com";
/// Stays below the rate limit of Spotify
const REQUEST_INTERVAL: Duration = Duration::from_millis(200);
/// Spotify can ask to wait longer than this, then the lookup fails and is tried again later
const MAX_RETRY_AFTER: u64 = 60;
/// The photo nearest above the size of the largest thumbnail
const MIN_IMAGE_SIZE: u32 = 512;
/// Fits the smaller pages of the Personal tier
const PAGE_SIZE: usize = 10;

/// The credentials of an app at Spotify
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyCredentials {
    /// Client ID
    pub client_id: String,
    /// Client secret
    pub client_secret: String,
}

pub(super) struct Spotify {
    credentials: Mutex<Option<SpotifyCredentials>>,
    token: Mutex<Option<(String, Instant)>>,
    accounts_url: String,
    api_url: String,
    throttle: Throttle,
}

impl Spotify {
    pub(super) const fn new(accounts_url: String, api_url: String) -> Self {
        Self {
            credentials: Mutex::new(None),
            token: Mutex::new(None),
            accounts_url,
            api_url,
            throttle: Throttle::new(REQUEST_INTERVAL),
        }
    }

    /// Use other credentials, none stops the lookups
    pub(super) fn set_credentials(&self, credentials: Option<SpotifyCredentials>) {
        let credentials = credentials
            .filter(|credentials| !credentials.client_id.is_empty())
            .filter(|credentials| !credentials.client_secret.is_empty());
        *lock(&self.credentials) = credentials;
        *lock(&self.token) = None;
    }

    /// The client ID that is used
    pub(super) fn client_id(&self) -> Option<String> {
        lock(&self.credentials)
            .as_ref()
            .map(|credentials| credentials.client_id.clone())
    }

    /// The JSON of an address of the API, none when Spotify does not know it
    fn get<T: DeserializeOwned>(&self, url: &str) -> Result<Option<T>> {
        let mut waited = false;
        loop {
            self.throttle.wait();
            let res = Request::get(url)
                .header("Authorization", format!("Bearer {}", self.token()?))
                .fetch()?;
            match res.status {
                Status::Ok => return Ok(Some(serde_json::from_slice(&res.body)?)),
                Status::NotFound => return Ok(None),
                Status::Unauthorized => {
                    // The token ended early, a new one is fetched the next time
                    *lock(&self.token) = None;
                }
                Status::TooManyRequests if !waited => {
                    let retry_after = res
                        .headers
                        .get("Retry-After")
                        .and_then(|value| value.parse::<u64>().ok())
                        .unwrap_or(1);
                    if retry_after <= MAX_RETRY_AFTER {
                        waited = true;
                        thread::sleep(Duration::from_secs(retry_after));
                        continue;
                    }
                }
                _ => {}
            }
            bail!("{url} answered {}", res.status);
        }
    }

    /// The first page of a search, with a query of fields like `artist:Name`
    fn search<T: DeserializeOwned>(
        &self,
        kind: &str,
        fields: &[(&str, &str)],
    ) -> Result<Option<T>> {
        let q = fields
            .iter()
            .map(|(field, value)| format!("{field}:{value}"))
            .collect::<Vec<_>>()
            .join(" ");
        let query = serde_urlencoded::to_string([
            ("q", q.as_str()),
            ("type", kind),
            ("limit", &PAGE_SIZE.to_string()),
        ])?;
        self.get(&format!("{}/v1/search?{query}", self.api_url))
    }

    /// All the items of a paged list, starting with a page that is already fetched
    fn get_all<T: DeserializeOwned>(&self, mut page: Page<T>) -> Result<Vec<T>> {
        let mut items = Vec::new();
        loop {
            items.extend(page.items);
            let Some(next) = page.next else {
                break;
            };
            match self.get::<Page<T>>(&next)? {
                Some(next) => page = next,
                None => break,
            }
        }
        Ok(items)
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

impl Source for Spotify {
    fn track_id_tag(&self) -> &'static str {
        "SPOTIFY_TRACK_ID"
    }

    fn find_artist(&self, name: &str) -> Result<Option<SourceArtist>> {
        let query = serde_urlencoded::to_string([
            ("q", name),
            ("type", "artist"),
            ("limit", &PAGE_SIZE.to_string()),
        ])?;
        let Some(results) =
            self.get::<ArtistSearch>(&format!("{}/v1/search?{query}", self.api_url))?
        else {
            return Ok(None);
        };
        let wanted = identity(&[name]);
        Ok(results
            .artists
            .items
            .into_iter()
            .find(|artist| identity(&[&artist.name]) == wanted)
            .map(|artist| SourceArtist {
                id: artist.id,
                image_url: best_image(artist.images).map(|image| image.url),
            }))
    }

    fn album_ids(&self, artist: &SourceArtist) -> Result<Vec<String>> {
        let url = format!(
            "{}/v1/artists/{}/albums?include_groups=album,single&limit={PAGE_SIZE}",
            self.api_url, artist.id
        );
        let Some(page) = self.get::<Page<SpotifyAlbumRef>>(&url)? else {
            return Ok(Vec::new());
        };
        Ok(self
            .get_all(page)?
            .into_iter()
            .map(|album| album.id)
            .collect())
    }

    fn album(&self, id: &str) -> Result<Option<SourceAlbum>> {
        let Some(album) = self.get::<SpotifyAlbum>(&format!("{}/v1/albums/{id}", self.api_url))?
        else {
            return Ok(None);
        };
        let tracks = self.get_all(album.tracks)?;
        let Some(artist) = album.artists.into_iter().next() else {
            return Ok(None);
        };
        Ok(Some(SourceAlbum {
            title: album.name,
            artist: artist.name,
            // Spotify calls EPs singles
            kind: match album.album_type.as_str() {
                "single" if tracks.len() >= 4 => AlbumKind::Ep,
                "single" => AlbumKind::Single,
                _ => AlbumKind::Album,
            },
            date: album.release_date.filter(|date| !date.is_empty()),
            label: album.label.filter(|label| !label.is_empty()),
            genres: album.genres.unwrap_or_default(),
            cover_url: best_image(album.images).map(|image| image.url),
            tracks: tracks
                .into_iter()
                .map(|track| SourceTrack {
                    id: track.id.unwrap_or_default(),
                    title: track.name,
                    artists: track
                        .artists
                        .into_iter()
                        .map(|artist| artist.name)
                        .collect(),
                    disc: track.disc_number.max(1),
                    track: track.track_number,
                    duration_ms: track.duration_ms,
                    explicit: Some(track.explicit),
                    isrc: None,
                })
                .collect(),
        }))
    }

    fn find_track(&self, query: &TrackQuery) -> Result<Option<(String, String)>> {
        // The id of a track at Spotify is exact
        if let Some(id) = query.spotify_id
            && let Some(track) =
                self.get::<SpotifyFullTrack>(&format!("{}/v1/tracks/{id}", self.api_url))?
        {
            return Ok(track.id.map(|id| (track.album.id, id)));
        }
        let Some(results) = self
            .search::<TrackSearch>("track", &[("track", query.title), ("artist", query.artist)])?
        else {
            return Ok(None);
        };
        Ok(
            best_match(results.tracks.items, query.artist, query.title, query.album)
                .and_then(|track| Some((track.album.id, track.id?))),
        )
    }

    fn find_album(&self, artist: &str, title: &str) -> Result<Option<String>> {
        let Some(results) =
            self.search::<AlbumSearch>("album", &[("album", title), ("artist", artist)])?
        else {
            return Ok(None);
        };
        Ok(best_match(results.albums.items, artist, title, None).map(|album| album.id))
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

// MARK: Responses
#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Page<T> {
    items: Vec<T>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct ArtistSearch {
    artists: Page<SpotifyArtist>,
}

#[derive(Deserialize)]
struct TrackSearch {
    tracks: Page<SpotifyFullTrack>,
}

#[derive(Deserialize)]
struct AlbumSearch {
    albums: Page<SpotifySearchAlbum>,
}

#[derive(Deserialize)]
struct SpotifyFullTrack {
    id: Option<String>,
    name: String,
    #[serde(default)]
    artists: Vec<SpotifyName>,
    album: SpotifySearchAlbum,
}

#[derive(Deserialize)]
struct SpotifySearchAlbum {
    id: String,
    name: String,
    #[serde(default)]
    artists: Vec<SpotifyName>,
}

#[derive(Deserialize)]
struct SpotifyArtist {
    id: String,
    name: String,
    #[serde(default)]
    images: Vec<SpotifyImage>,
}

impl SearchResult for SpotifyFullTrack {
    fn artists(&self) -> Vec<&str> {
        self.artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect()
    }

    fn title(&self) -> &str {
        &self.name
    }

    fn album(&self) -> Option<&str> {
        Some(&self.album.name)
    }
}

impl SearchResult for SpotifySearchAlbum {
    fn artists(&self) -> Vec<&str> {
        self.artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect()
    }

    fn title(&self) -> &str {
        &self.name
    }
}

#[derive(Deserialize)]
struct SpotifyImage {
    url: String,
    width: Option<u32>,
}

#[derive(Deserialize)]
struct SpotifyAlbumRef {
    id: String,
}

#[derive(Deserialize)]
struct SpotifyAlbum {
    name: String,
    album_type: String,
    artists: Vec<SpotifyName>,
    release_date: Option<String>,
    label: Option<String>,
    genres: Option<Vec<String>>,
    #[serde(default)]
    images: Vec<SpotifyImage>,
    tracks: Page<SpotifyTrack>,
}

#[derive(Deserialize)]
struct SpotifyName {
    name: String,
}

#[derive(Deserialize)]
struct SpotifyTrack {
    id: Option<String>,
    name: String,
    artists: Vec<SpotifyName>,
    disc_number: i64,
    track_number: i64,
    duration_ms: i64,
    explicit: bool,
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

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

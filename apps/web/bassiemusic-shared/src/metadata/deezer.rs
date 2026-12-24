/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The catalog of Deezer, which needs no account.

use std::thread;
use std::time::Duration;

use anyhow::{Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use small_http::{Request, Status};

use crate::metadata::{
    SearchResult, Source, SourceAlbum, SourceArtist, SourceTrack, Throttle, TrackQuery, best_match,
};
use crate::models::AlbumKind;
use crate::text::identity;

pub(super) const API_URL: &str = "https://api.deezer.com";
/// Deezer allows 50 requests in 5 seconds
const REQUEST_INTERVAL: Duration = Duration::from_millis(110);
/// How long to wait when Deezer still says there were too many requests
const QUOTA_WAIT: Duration = Duration::from_secs(5);
/// The codes of the errors that Deezer answers with a 200 status
const QUOTA_ERROR: i64 = 4;
const NOT_FOUND_ERROR: i64 = 800;
const PAGE_SIZE: usize = 100;

pub(super) struct Deezer {
    api_url: String,
    throttle: Throttle,
}

impl Deezer {
    pub(super) const fn new(api_url: String) -> Self {
        Self {
            api_url,
            throttle: Throttle::new(REQUEST_INTERVAL),
        }
    }

    /// The JSON of a path, none when Deezer does not know it
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>> {
        let mut waited = false;
        loop {
            self.throttle.wait();
            let res = Request::get(format!("{}{path}", self.api_url)).fetch()?;
            if res.status != Status::Ok {
                bail!("{path} answered {}", res.status);
            }
            let value = serde_json::from_slice::<serde_json::Value>(&res.body)?;
            let error = value.get("error").map(|error| error["code"].as_i64());
            match error {
                None => return Ok(Some(serde_json::from_value(value)?)),
                Some(Some(QUOTA_ERROR)) if !waited => {
                    waited = true;
                    thread::sleep(QUOTA_WAIT);
                }
                Some(Some(NOT_FOUND_ERROR)) => return Ok(None),
                Some(code) => bail!("{path} answered error {code:?}"),
            }
        }
    }

    /// The first page of a search with the fields of the advanced search, like `artist:"Name"`
    fn search<T: DeserializeOwned>(&self, kind: &str, fields: &[(&str, &str)]) -> Result<Vec<T>> {
        let q = fields
            .iter()
            .map(|(field, value)| format!("{field}:\"{}\"", value.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");
        let query = serde_urlencoded::to_string([("q", q.as_str()), ("limit", "10")])?;
        Ok(self
            .get::<List<T>>(&format!("/search/{kind}?{query}"))?
            .map(|list| list.data)
            .unwrap_or_default())
    }

    /// All the items of a paged list
    fn get_all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        let mut items = Vec::new();
        loop {
            let separator = if path.contains('?') { '&' } else { '?' };
            let page = format!("{path}{separator}limit={PAGE_SIZE}&index={}", items.len());
            let Some(list) = self.get::<List<T>>(&page)? else {
                break;
            };
            let is_last = list.next.is_none() || list.data.is_empty();
            items.extend(list.data);
            if is_last {
                break;
            }
        }
        Ok(items)
    }
}

impl Source for Deezer {
    fn track_id_tag(&self) -> &'static str {
        "DEEZER_TRACK_ID"
    }

    fn find_artist(&self, name: &str) -> Result<Option<SourceArtist>> {
        let query = serde_urlencoded::to_string([("q", name), ("limit", "10")])?;
        let Some(results) = self.get::<List<DeezerArtist>>(&format!("/search/artist?{query}"))?
        else {
            return Ok(None);
        };
        let wanted = identity(&[name]);
        Ok(results
            .data
            .into_iter()
            .find(|artist| identity(&[&artist.name]) == wanted)
            .map(|artist| SourceArtist {
                id: artist.id.to_string(),
                // Artists without a photo have a placeholder without a hash in its address
                image_url: artist
                    .picture_xl
                    .filter(|url| !url.is_empty() && !url.contains("/artist//")),
            }))
    }

    fn album_ids(&self, artist: &SourceArtist) -> Result<Vec<String>> {
        Ok(self
            .get_all::<DeezerAlbumRef>(&format!("/artist/{}/albums", artist.id))?
            .into_iter()
            .filter(|album| album.record_type != "compile")
            .map(|album| album.id.to_string())
            .collect())
    }

    fn album(&self, id: &str) -> Result<Option<SourceAlbum>> {
        let Some(album) = self.get::<DeezerAlbum>(&format!("/album/{id}"))? else {
            return Ok(None);
        };
        let tracks = self.get_all::<DeezerTrack>(&format!("/album/{id}/tracks"))?;
        Ok(Some(SourceAlbum {
            title: album.title,
            artist: album.artist.name,
            kind: match album.record_type.as_str() {
                "single" => AlbumKind::Single,
                "ep" => AlbumKind::Ep,
                _ => AlbumKind::Album,
            },
            date: album.release_date.filter(|date| !date.starts_with("0000")),
            label: album.label.filter(|label| !label.is_empty()),
            genres: album
                .genres
                .map(|genres| genres.data.into_iter().map(|genre| genre.name).collect())
                .unwrap_or_default(),
            cover_url: album.cover_xl.filter(|url| !url.is_empty()),
            tracks: tracks
                .into_iter()
                .map(|track| SourceTrack {
                    id: track.id.to_string(),
                    title: track.title,
                    artists: vec![track.artist.name],
                    disc: track.disk_number.unwrap_or(1).max(1),
                    track: track.track_position.unwrap_or(0),
                    duration_ms: track.duration * 1000,
                    explicit: track.explicit_lyrics,
                    isrc: track.isrc.filter(|isrc| !isrc.is_empty()),
                })
                .collect(),
        }))
    }

    fn find_track(&self, query: &TrackQuery) -> Result<Option<(String, String)>> {
        let results = self.search::<DeezerSearchTrack>(
            "track",
            &[("artist", query.artist), ("track", query.title)],
        )?;
        Ok(best_match(results, query.artist, query.title, query.album)
            .map(|track| (track.album.id.to_string(), track.id.to_string())))
    }

    fn find_album(&self, artist: &str, title: &str) -> Result<Option<String>> {
        let results =
            self.search::<DeezerSearchAlbum>("album", &[("artist", artist), ("album", title)])?;
        Ok(best_match(results, artist, title, None).map(|album| album.id.to_string()))
    }
}

// MARK: Responses
#[derive(Deserialize)]
struct List<T> {
    data: Vec<T>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct DeezerArtist {
    id: i64,
    name: String,
    picture_xl: Option<String>,
}

#[derive(Deserialize)]
struct DeezerAlbumRef {
    id: i64,
    #[serde(default)]
    record_type: String,
}

#[derive(Deserialize)]
struct DeezerAlbum {
    title: String,
    artist: DeezerName,
    #[serde(default)]
    record_type: String,
    release_date: Option<String>,
    label: Option<String>,
    genres: Option<DeezerGenres>,
    cover_xl: Option<String>,
}

#[derive(Deserialize)]
struct DeezerGenres {
    data: Vec<DeezerName>,
}

#[derive(Deserialize)]
struct DeezerName {
    name: String,
}

#[derive(Deserialize)]
struct DeezerSearchTrack {
    id: i64,
    title: String,
    artist: DeezerName,
    album: DeezerSearchAlbumRef,
}

#[derive(Deserialize)]
struct DeezerSearchAlbumRef {
    id: i64,
    title: String,
}

#[derive(Deserialize)]
struct DeezerSearchAlbum {
    id: i64,
    title: String,
    artist: DeezerName,
}

impl SearchResult for DeezerSearchTrack {
    fn artists(&self) -> Vec<&str> {
        vec![&self.artist.name]
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn album(&self) -> Option<&str> {
        Some(&self.album.title)
    }
}

impl SearchResult for DeezerSearchAlbum {
    fn artists(&self) -> Vec<&str> {
        vec![&self.artist.name]
    }

    fn title(&self) -> &str {
        &self.title
    }
}

#[derive(Deserialize)]
struct DeezerTrack {
    id: i64,
    title: String,
    artist: DeezerName,
    isrc: Option<String>,
    duration: i64,
    track_position: Option<i64>,
    disk_number: Option<i64>,
    explicit_lyrics: Option<bool>,
}

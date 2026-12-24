/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The metadata of the artists from the catalogs of Deezer and Spotify: their photos, and their
//! albums, EPs and singles that are not in the music folder, as catalog tracks without a file. See
//! docs/architecture.md of the server.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use bsql::Connection;
use jiff::Timestamp;
use small_http::{Request, Status};
use uuid::Uuid;

use crate::covers::{Covers, MAX_FILE_SIZE};
use crate::database::{all, change, find_by};
use crate::library::{
    BATCH_SIZE, Changes, Revisions, delete, move_likes, put_album, put_artist, put_track,
    remove_unused,
};
use crate::metadata::deezer::Deezer;
use crate::metadata::spotify::Spotify;
pub use crate::metadata::spotify::SpotifyCredentials;
use crate::models::{Album, AlbumKind, Artist, ItemType, Track, TrackMetadata};
use crate::scanner::{Scanner, refresh_albums, refresh_artists};
use crate::spotify_import::resolve_queue;
use crate::text::{base_identity, identity, search_text, sort_key};

mod deezer;
mod spotify;
#[cfg(test)]
mod tests;

/// Artists without a photo are looked up again after this time
const IMAGE_RETRY_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The releases of an artist are looked up again after this time, to find the new ones
const CATALOG_RETRY_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A run stops after this many failed lookups in a row, like when the catalogs can't be reached
pub(crate) const MAX_FAILURES: usize = 3;
/// Artists that are not one person or band
const SKIPPED_ARTISTS: &[&str] = &["Various Artists", "Unknown Artist"];

// MARK: Sources
/// An artist in a catalog
pub(crate) struct SourceArtist {
    /// Id in the catalog
    pub id: String,
    /// The photo
    pub image_url: Option<String>,
}

/// An album, EP or single in a catalog with its tracks
pub(crate) struct SourceAlbum {
    pub title: String,
    /// The first album artist
    pub artist: String,
    pub kind: AlbumKind,
    pub date: Option<String>,
    pub label: Option<String>,
    pub genres: Vec<String>,
    pub cover_url: Option<String>,
    pub tracks: Vec<SourceTrack>,
}

/// A track in a catalog
pub(crate) struct SourceTrack {
    /// Id in the catalog
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub disc: i64,
    pub track: i64,
    pub duration_ms: i64,
    pub explicit: Option<bool>,
    pub isrc: Option<String>,
}

/// A track to find in a catalog
pub(crate) struct TrackQuery<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub album: Option<&'a str>,
    /// Its id at Spotify
    pub spotify_id: Option<&'a str>,
}

/// A catalog of music
pub(crate) trait Source {
    /// The extra tag of a catalog track with its id in the catalog, like `DEEZER_TRACK_ID`
    fn track_id_tag(&self) -> &'static str;

    /// The artist with exactly this name, none when the catalog does not know it
    fn find_artist(&self, name: &str) -> Result<Option<SourceArtist>>;

    /// The ids of the albums, EPs and singles of an artist, without compilations
    fn album_ids(&self, artist: &SourceArtist) -> Result<Vec<String>>;

    /// An album with its tracks, none when it is gone
    fn album(&self, id: &str) -> Result<Option<SourceAlbum>>;

    /// The ids of the album with the track and of the track, none when the catalog does not know it
    fn find_track(&self, query: &TrackQuery) -> Result<Option<(String, String)>>;

    /// The id of the album of the artist with the title, none when the catalog does not know it
    fn find_album(&self, artist: &str, title: &str) -> Result<Option<String>>;
}

/// A result of a search for a track or album in a catalog
pub(crate) trait SearchResult {
    fn artists(&self) -> Vec<&str>;
    fn title(&self) -> &str;
    /// The album of a track
    fn album(&self) -> Option<&str> {
        None
    }
}

/// The best result of a search: by the same artist with the same title without versions, the one
/// with the exact title and on the wanted album first
pub(crate) fn best_match<T: SearchResult>(
    results: Vec<T>,
    artist: &str,
    title: &str,
    album: Option<&str>,
) -> Option<T> {
    let (artist, exact, base) = (
        identity(&[artist]),
        identity(&[title]),
        base_identity(title),
    );
    let album = album.map(base_identity);
    results
        .into_iter()
        .filter(|result| {
            result
                .artists()
                .iter()
                .any(|name| identity(&[name]) == artist)
                && base_identity(result.title()) == base
        })
        .min_by_key(|result| {
            (
                identity(&[result.title()]) != exact,
                album.is_some() && album != result.album().map(base_identity),
            )
        })
}

/// Waits between the requests to a catalog, to stay below its rate limit
pub(crate) struct Throttle {
    interval: Duration,
    last: Mutex<Option<Instant>>,
}

impl Throttle {
    pub(crate) const fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: Mutex::new(None),
        }
    }

    pub(crate) fn wait(&self) {
        let mut last = lock(&self.last);
        if let Some(elapsed) = last.map(|last| last.elapsed())
            && elapsed < self.interval
        {
            thread::sleep(self.interval - elapsed);
        }
        *last = Some(Instant::now());
    }
}

/// Download an image of a catalog
fn fetch_image(url: &str) -> Result<Vec<u8>> {
    let res = Request::get(url).fetch()?;
    if res.status != Status::Ok || res.body.len() > MAX_FILE_SIZE {
        bail!("image answered {}", res.status);
    }
    Ok(res.body)
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// MARK: Metadata
/// Looks up the metadata of the artists and the imports of the server: at Spotify when it has
/// credentials, and at Deezer with the catalog. Does nothing without either.
pub struct Metadata {
    deezer: Deezer,
    spotify: Spotify,
    catalog: AtomicBool,
    running: Mutex<()>,
    syncing: AtomicBool,
}

impl Default for Metadata {
    fn default() -> Self {
        Self::with_urls(deezer::API_URL, spotify::ACCOUNTS_URL, spotify::API_URL)
    }
}

/// Ends the sync, also when it failed
struct RunningSync<'a>(&'a AtomicBool);

impl Drop for RunningSync<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// An artist that has to be looked up
struct DueArtist {
    id: Uuid,
    name: String,
    needs_image: bool,
    needs_catalog: bool,
}

impl Metadata {
    /// Use other addresses than those of Deezer and Spotify, for tests
    pub fn with_urls(
        deezer_url: impl Into<String>,
        spotify_accounts_url: impl Into<String>,
        spotify_api_url: impl Into<String>,
    ) -> Self {
        Self {
            deezer: Deezer::new(deezer_url.into()),
            spotify: Spotify::new(spotify_accounts_url.into(), spotify_api_url.into()),
            catalog: AtomicBool::new(false),
            running: Mutex::default(),
            syncing: AtomicBool::new(false),
        }
    }

    /// Use other Spotify credentials, none stops the lookups at Spotify
    pub fn set_spotify_credentials(&self, credentials: Option<SpotifyCredentials>) {
        self.spotify.set_credentials(credentials);
    }

    /// The client ID of Spotify that is used
    pub fn spotify_client_id(&self) -> Option<String> {
        self.spotify.client_id()
    }

    /// Whether the releases of the artists are added as catalog tracks
    pub fn set_catalog(&self, enabled: bool) {
        self.catalog.store(enabled, Ordering::Relaxed);
    }

    /// Whether a sync is running
    pub fn is_syncing(&self) -> bool {
        self.syncing.load(Ordering::Relaxed)
    }

    /// Replace the catalog tracks that got a file, then look up the queued items of the imports
    /// and the artists that were not looked up yet. Only the server runs it. Does nothing when a
    /// sync is already running.
    pub fn sync(&self, database: &Connection, covers: &Covers, scanner: &Scanner) -> Result<()> {
        let Ok(_running) = self.running.try_lock() else {
            return Ok(());
        };
        self.syncing.store(true, Ordering::Relaxed);
        let _syncing = RunningSync(&self.syncing);

        let mut changes = Changes::default();
        merge_found_tracks(database, scanner, &mut changes)?;
        let mut albums = changes.albums.len();
        if albums > 0 {
            refresh_albums(database, &changes)?;
            changes = Changes::default();
        }
        let catalog = self.catalog.load(Ordering::Relaxed);
        let has_spotify = self.spotify.client_id().is_some();
        // The imports of the users first, they wait for it
        let mut sources = Vec::<&dyn Source>::new();
        if catalog {
            sources.push(&self.deezer);
        }
        if has_spotify {
            sources.push(&self.spotify);
        }
        let resolved = if sources.is_empty() {
            0
        } else {
            resolve_queue(database, covers, scanner, &sources)?
        };
        let artists = if catalog || has_spotify {
            due_artists(database, catalog)?
        } else {
            Vec::new()
        };

        let (mut photos, mut failures) = (0, 0);
        for artist in &artists {
            match self.sync_artist(database, covers, scanner, &mut changes, artist) {
                Ok(found) => {
                    failures = 0;
                    photos += usize::from(found);
                }
                Err(error) => {
                    // The artist is looked up again with the next sync
                    log::warn!("Can't look up {:?}: {error:#}", artist.name);
                    failures += 1;
                    if failures == MAX_FAILURES {
                        break;
                    }
                }
            }
            // The new albums are shown with their details while the others are looked up
            if !changes.albums.is_empty() {
                albums += changes.albums.len();
                refresh_albums(database, &changes)?;
                changes = Changes::default();
            }
        }
        if photos > 0 || albums > 0 || resolved > 0 {
            log::info!(
                "Found {photos} artist photos, changed {albums} albums and resolved {resolved} imported items from the catalogs"
            );
            refresh_artists(database)?;
        }
        Ok(())
    }

    /// Look up the photo and releases of an artist, returns whether a photo was found
    fn sync_artist(
        &self,
        db: &Connection,
        covers: &Covers,
        scanner: &Scanner,
        changes: &mut Changes,
        artist: &DueArtist,
    ) -> Result<bool> {
        let name = artist.name.as_str();
        let skipped = SKIPPED_ARTISTS.contains(&name);
        let catalog = self.catalog.load(Ordering::Relaxed);
        let has_spotify = self.spotify.client_id().is_some();
        let deezer = if !skipped && catalog {
            self.deezer.find_artist(name)?
        } else {
            None
        };
        let spotify = if !skipped
            && has_spotify
            && (artist.needs_image || artist.needs_catalog && deezer.is_none())
        {
            self.spotify.find_artist(name)?
        } else {
            None
        };

        let mut found = false;
        if artist.needs_image {
            // The photos of Spotify are better
            let url = [&spotify, &deezer]
                .into_iter()
                .find_map(|artist| artist.as_ref()?.image_url.clone());
            let image_id = match url {
                Some(url) => covers.store(&fetch_image(&url)?)?,
                None => None,
            };
            found = image_id.is_some();
            db.execute(
                "UPDATE artists SET image_id = ?, image_checked_at = ? WHERE id = ?",
                (image_id, Timestamp::now(), artist.id),
            )?;
        }
        if artist.needs_catalog {
            let source = match (&deezer, &spotify) {
                (Some(found), _) => Some((&self.deezer as &dyn Source, found)),
                (None, Some(found)) => Some((&self.spotify as &dyn Source, found)),
                (None, None) => None,
            };
            if let Some((source, found)) = source {
                import_releases(db, covers, scanner, changes, source, &artist.name, found)?;
            }
            db.execute(
                "UPDATE artists SET catalog_checked_at = ? WHERE id = ?",
                (Timestamp::now(), artist.id),
            )?;
        }
        Ok(found)
    }
}

/// The artists with music of their own that were not looked up yet, also the album artists of
/// catalog tracks. Only album artists with files and liked artists get their releases, as the ones
/// that only appear on tracks have too many.
fn due_artists(database: &Connection, catalog: bool) -> Result<Vec<DueArtist>> {
    let now = Timestamp::now();
    Ok(all::<(Uuid, String, bool, bool)>(
        database,
        "SELECT ar.id, ar.name,
                ar.image_checked_at IS NULL OR (ar.image_id IS NULL AND ar.image_checked_at < ?1),
                ?3 AND (ar.catalog_checked_at IS NULL OR ar.catalog_checked_at < ?2) AND ar.id IN
                    (SELECT l.artist_id FROM album_artists l JOIN tracks t ON t.album_id = l.album_id
                        WHERE t.catalog = 0 AND t.missing_at IS NULL
                    UNION SELECT item_id FROM likes WHERE item_type = ?4 AND liked = 1)
            FROM artists ar
            WHERE ar.id IN (SELECT artist_id FROM album_artists
                    UNION SELECT l.artist_id FROM track_artists l JOIN tracks t ON t.id = l.track_id WHERE t.catalog = 0)
            ORDER BY ar.sort_name",
        (
            now - IMAGE_RETRY_AFTER,
            now - CATALOG_RETRY_AFTER,
            catalog,
            ItemType::Artist,
        ),
    )?
    .into_iter()
    .filter(|(_, _, needs_image, needs_catalog)| *needs_image || *needs_catalog)
    .map(|(id, name, needs_image, needs_catalog)| DueArtist {
        id,
        name,
        needs_image,
        needs_catalog,
    })
    .collect())
}

// MARK: Importing
/// Where the new tracks of a release go
struct Plan {
    /// The album that is the same release, none for a new album
    album_id: Option<Uuid>,
    /// The title of that album
    title: String,
    /// The tracks of the release that the album does not have
    tracks: Vec<usize>,
}

/// Add the releases of an artist that are not in the library as catalog tracks
pub(crate) fn import_releases(
    db: &Connection,
    covers: &Covers,
    scanner: &Scanner,
    changes: &mut Changes,
    source: &dyn Source,
    name: &str,
    found: &SourceArtist,
) -> Result<()> {
    let wanted = identity(&[name]);
    for album_id in source.album_ids(found)? {
        let Some(album) = source.album(&album_id)? else {
            continue;
        };
        // Releases on which the artist only appears are not theirs
        if identity(&[&album.artist]) != wanted {
            continue;
        }
        import_album(db, covers, scanner, changes, source.track_id_tag(), &album)?;
    }
    Ok(())
}

/// Add the tracks of a release that are not in the library as catalog tracks, its album artist is
/// added when the library does not have them
pub(crate) fn import_album(
    db: &Connection,
    covers: &Covers,
    scanner: &Scanner,
    changes: &mut Changes,
    track_id_tag: &str,
    album: &SourceAlbum,
) -> Result<()> {
    let artist = find_by::<Artist>(db, "identity", identity(&[&album.artist]))?;
    let Some(plan) = plan_release(db, artist.as_ref().map(|artist| artist.id), album)? else {
        return Ok(());
    };
    // A cover that can't be loaded is no reason to look up the artist again
    let cover_id = album.cover_url.as_deref().and_then(|url| {
        fetch_image(url)
            .and_then(|image| covers.store(&image))
            .inspect_err(|error| log::warn!("Can't load the cover of {:?}: {error:#}", album.title))
            .ok()
            .flatten()
    });
    let _paused = scanner.pause();
    change(db, |db, revisions| {
        // Keeps how the files write the name of the artist
        let (artist_id, artist_name) = match &artist {
            Some(artist) => (artist.id, artist.name.clone()),
            None => (
                put_artist(db, revisions, changes, &album.artist, None, None)?,
                album.artist.clone(),
            ),
        };
        let artist = (artist_id, artist_name.as_str());
        save_release(
            db,
            revisions,
            changes,
            track_id_tag,
            artist,
            album,
            &plan,
            cover_id,
        )
    })
}

/// Whether two tracks of an album are the same, also when they are of another release of it
fn is_same_track(a: (i64, i64, &str), b: (i64, i64, &str)) -> bool {
    (a.1 > 0 && (a.0, a.1) == (b.0, b.1)) || base_identity(a.2) == base_identity(b.2)
}

/// Find the album of the artist that is the same release, with the tracks it does not have. None
/// when it has all of them.
fn plan_release(
    db: &Connection,
    artist_id: Option<Uuid>,
    album: &SourceAlbum,
) -> Result<Option<Plan>> {
    let albums = match artist_id {
        Some(artist_id) => all::<(Uuid, String)>(
            db,
            "SELECT a.id, a.title FROM albums a JOIN album_artists l ON l.album_id = a.id AND l.position = 0
                WHERE l.artist_id = ?",
            artist_id,
        )?,
        None => Vec::new(),
    };
    let exact = identity(&[&album.title]);
    let base = base_identity(&album.title);
    let same = albums
        .iter()
        .find(|(_, title)| identity(&[title]) == exact)
        .or_else(|| {
            albums
                .iter()
                .find(|(_, title)| base_identity(title) == base)
        });
    // Also the missing tracks, they come back with their files
    let existing = match same {
        Some((id, _)) => all::<(i64, i64, String)>(
            db,
            "SELECT disc, track, title FROM tracks WHERE album_id = ?",
            *id,
        )?,
        None => Vec::new(),
    };
    let tracks = album
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            !existing.iter().any(|(disc, number, title)| {
                is_same_track(
                    (*disc, *number, title),
                    (track.disc, track.track, &track.title),
                )
            })
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if tracks.is_empty() {
        return Ok(None);
    }
    Ok(Some(Plan {
        album_id: same.map(|(id, _)| *id),
        title: same.map_or_else(|| album.title.clone(), |(_, title)| title.clone()),
        tracks,
    }))
}

/// The id of the artist with a name, which keeps how the files write it
fn find_or_put_artist(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    name: &str,
) -> Result<Uuid> {
    match find_by::<Artist>(db, "identity", identity(&[name]))? {
        Some(artist) => Ok(artist.id),
        None => put_artist(db, revisions, changes, name, None, None),
    }
}

#[allow(clippy::too_many_arguments)]
fn save_release(
    db: &Connection,
    revisions: &mut Revisions,
    changes: &mut Changes,
    track_id_tag: &str,
    (artist_id, artist_name): (Uuid, &str),
    album: &SourceAlbum,
    plan: &Plan,
    cover_id: Option<String>,
) -> Result<()> {
    let album_id = match plan.album_id {
        Some(id) => {
            changes.albums.insert(id);
            id
        }
        None => put_album(
            db,
            revisions,
            changes,
            Album {
                identity: identity(&[artist_name, &plan.title]),
                sort_title: sort_key(&plan.title),
                search: search_text(&format!("{} {artist_name}", plan.title)),
                title: plan.title.clone(),
                artist: artist_name.to_string(),
                created_at: revisions.now,
                ..Default::default()
            },
            &[artist_id],
        )?,
    };
    let disc_total = album.tracks.iter().map(|track| track.disc).max();
    let year = album
        .date
        .as_deref()
        .and_then(|date| date.get(..4)?.parse::<u16>().ok());
    let kind = match album.kind {
        AlbumKind::Album => "album",
        AlbumKind::Ep => "ep",
        AlbumKind::Single => "single",
    };
    let mut track_totals = HashMap::<i64, i64>::new();
    for track in &album.tracks {
        *track_totals.entry(track.disc).or_default() += 1;
    }

    for track in plan.tracks.iter().map(|index| &album.tracks[*index]) {
        let mut artist_ids = Vec::new();
        for name in &track.artists {
            let id = if identity(&[name]) == identity(&[artist_name]) {
                artist_id
            } else {
                find_or_put_artist(db, revisions, changes, name)?
            };
            if !artist_ids.contains(&id) {
                artist_ids.push(id);
            }
        }
        if artist_ids.is_empty() {
            artist_ids.push(artist_id);
        }
        let credit = if track.artists.is_empty() {
            artist_name.to_string()
        } else {
            track.artists.join(", ")
        };
        let track_total = track_totals.get(&track.disc).copied();
        let metadata = TrackMetadata {
            track_total: track_total.map(|total| total as u32),
            disc_total: disc_total.map(|total| total as u32),
            date: album.date.clone(),
            year,
            genres: album.genres.clone(),
            isrc: track.isrc.clone(),
            label: album.label.clone(),
            extra: BTreeMap::from([
                ("RELEASETYPE".to_string(), vec![kind.to_string()]),
                (track_id_tag.to_string(), vec![track.id.clone()]),
            ]),
            ..Default::default()
        };
        let row = Track {
            album_id,
            // The same identity as a file with these tags, so that the file takes its place
            identity: identity(&[
                artist_name,
                &plan.title,
                &track.disc.to_string(),
                &track.track.to_string(),
                &track.title,
            ]),
            sort_title: sort_key(&track.title),
            search: search_text(&format!("{} {credit} {}", track.title, plan.title)),
            title: track.title.clone(),
            artist: credit,
            disc: track.disc,
            disc_total,
            track: track.track,
            track_total,
            duration_ms: track.duration_ms,
            explicit: track.explicit,
            cover_id: cover_id.clone(),
            catalog: true,
            created_at: revisions.now,
            metadata: serde_json::to_string(&metadata)?,
            ..Default::default()
        };
        put_track(db, revisions, changes, row, &artist_ids, &album.genres)?;
    }
    Ok(())
}

// MARK: Merging
/// Replace the catalog tracks of which a file is now in the same album by the track of that file.
/// Its likes and places in playlists go to that track.
fn merge_found_tracks(
    database: &Connection,
    scanner: &Scanner,
    changes: &mut Changes,
) -> Result<()> {
    let mut albums =
        HashMap::<Uuid, (Vec<(Uuid, i64, i64, String)>, Vec<(Uuid, i64, i64, String)>)>::new();
    for (id, album_id, catalog, disc, number, title) in all::<(Uuid, Uuid, bool, i64, i64, String)>(
        database,
        "SELECT id, album_id, catalog, disc, track, title FROM tracks WHERE remote = 0
            AND album_id IN (SELECT album_id FROM tracks WHERE catalog = 1 AND remote = 0)",
        (),
    )? {
        let (files, catalog_tracks) = albums.entry(album_id).or_default();
        if catalog { catalog_tracks } else { files }.push((id, disc, number, title));
    }
    let mut merges = Vec::new();
    for (album_id, (files, catalog_tracks)) in &albums {
        for (from, disc, number, title) in catalog_tracks {
            if let Some((to, ..)) =
                files
                    .iter()
                    .find(|(_, other_disc, other_number, other_title)| {
                        is_same_track(
                            (*disc, *number, title),
                            (*other_disc, *other_number, other_title),
                        )
                    })
            {
                merges.push((*from, *to, *album_id));
            }
        }
    }
    if merges.is_empty() {
        return Ok(());
    }

    let _paused = scanner.pause();
    for merges in merges.chunks(BATCH_SIZE) {
        change(database, |db, revisions| {
            for (from, to, album_id) in merges {
                merge_track(db, revisions, *from, *to)?;
                changes.albums.insert(*album_id);
            }
            Ok(())
        })?;
    }
    log::info!("Replaced {} catalog tracks by their files", merges.len());
    change(database, |db, revisions| {
        remove_unused(db, revisions, changes)
    })
}

fn merge_track(db: &Connection, revisions: &mut Revisions, from: Uuid, to: Uuid) -> Result<()> {
    for playlist_id in all::<Uuid>(
        db,
        "SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id = ?",
        from,
    )? {
        db.execute(
            "UPDATE playlists SET revision = ? WHERE id = ?",
            (revisions.next(), playlist_id),
        )?;
    }
    db.execute(
        "UPDATE playlist_tracks SET track_id = ? WHERE track_id = ?",
        (to, from),
    )?;
    // The imported tracks of playlists after it are placed after the file
    db.execute(
        "UPDATE import_queue SET item_id = ? WHERE item_id = ?",
        (to, from),
    )?;
    move_likes(db, revisions, ItemType::Track, from, to)?;
    delete(db, revisions, ItemType::Track, from, None)
}

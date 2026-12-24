/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{HashMap, HashSet};

use bassiemusic_shared::api;
use bassiemusic_shared::controllers::require_own_user;
use bassiemusic_shared::database::{
    SyncedRow, all, change, database_id, id_literals, read, sync_start,
};
use bassiemusic_shared::library::{ALBUM_ARTISTS, LinkTable, TRACK_ARTISTS};
use bassiemusic_shared::models::{Album, Artist, ItemType, Track};
use bassiemusic_shared::text::track_file_name;
use bassiemusic_shared::user_data::{UserChanges, changes_between, merge_changes, page_end};
use bsql::Connection;
use serde::Deserialize;
use small_web_framework::field_error;
use small_web_framework::prelude::*;
use uuid::Uuid;
use validate::Validate;

use crate::context::Context;

// MARK: Library
/// The most changes in one answer
const MAX_LIMIT: i64 = 5000;

#[derive(Deserialize, Validate)]
#[serde(default, rename_all = "camelCase")]
struct SyncQuery {
    #[validate(range(min = 0))]
    cursor: i64,
    database_id: Option<String>,
    #[validate(range(min = 1, max = MAX_LIMIT))]
    limit: i64,
}

impl Default for SyncQuery {
    fn default() -> Self {
        Self {
            cursor: 0,
            database_id: None,
            limit: 1000,
        }
    }
}

pub(crate) fn sync_library(req: &Request, ctx: &Context) -> Result<Response> {
    let query = req.validated_query::<SyncQuery>()?;
    // The queries have to see the same state, otherwise an album can move to the next page while
    // its tracks are in this one. A snapshot does that without waiting for scans and imports.
    read(&ctx.library.database, |db, current| {
        let after = sync_start(db, query.cursor, current, query.database_id.as_deref())?;
        library_changes(db, after, current, query.limit)
    })
    .map(Response::with_json)
}

/// The rows with a revision in one page
struct Page {
    after: i64,
    until: i64,
}

impl Page {
    /// The rows in the page, and the ones that are needed but come in a later page
    fn rows<T: SyncedRow>(&self, db: &Connection, needed: &HashSet<Uuid>) -> Result<Vec<T>> {
        all(
            db,
            format!(
                "SELECT {} FROM {} WHERE revision > {after} AND (revision <= {until} OR id IN ({}))
                    ORDER BY revision",
                T::COLUMNS,
                T::TABLE,
                id_literals(needed.iter().copied()),
                after = self.after,
                until = self.until,
            ),
            (),
        )
    }
}

fn library_changes(
    db: &Connection,
    after: i64,
    current: i64,
    limit: i64,
) -> Result<api::LibrarySyncResponse> {
    let mut revisions = all::<i64>(
        db,
        format!(
            "SELECT revision FROM (SELECT * FROM (SELECT revision FROM artists WHERE revision > {after} ORDER BY revision LIMIT {limit} + 1)
                UNION ALL SELECT * FROM (SELECT revision FROM albums WHERE revision > {after} ORDER BY revision LIMIT {limit} + 1)
                UNION ALL SELECT * FROM (SELECT revision FROM tracks WHERE revision > {after} ORDER BY revision LIMIT {limit} + 1)
                UNION ALL SELECT * FROM (SELECT revision FROM deletions WHERE revision > {after} AND user_id IS NULL
                    ORDER BY revision LIMIT {limit} + 1))
                ORDER BY revision LIMIT {limit} + 1"
        ),
        (),
    )?;
    let has_more = revisions.len() as i64 > limit;
    if has_more {
        revisions.pop();
    }
    let page = Page {
        after,
        until: match revisions.last() {
            Some(last) if has_more => *last,
            _ => current,
        },
    };

    let tracks = page.rows::<Track>(db, &HashSet::new())?;
    let track_artists = links(db, TRACK_ARTISTS, tracks.iter().map(|track| track.id))?;
    let album_ids = tracks
        .iter()
        .map(|track| track.album_id)
        .collect::<HashSet<_>>();
    let albums = page.rows::<Album>(db, &album_ids)?;
    // The names of tracks need all of their albums
    let track_albums = all::<Album>(
        db,
        format!(
            "SELECT {} FROM albums WHERE id IN ({})",
            Album::columns(),
            id_literals(album_ids.iter().copied())
        ),
        (),
    )?
    .into_iter()
    .map(|album| (album.id, album))
    .collect::<HashMap<_, _>>();
    let album_artists = links(
        db,
        ALBUM_ARTISTS,
        album_ids
            .into_iter()
            .chain(albums.iter().map(|album| album.id)),
    )?;
    let artist_ids = track_artists
        .values()
        .chain(album_artists.values())
        .flatten()
        .copied()
        .collect::<HashSet<_>>();
    let artists = page.rows::<Artist>(db, &artist_ids)?;
    let artist_names = all::<(Uuid, String)>(
        db,
        format!(
            "SELECT id, name FROM artists WHERE id IN ({})",
            id_literals(artist_ids)
        ),
        (),
    )?
    .into_iter()
    .collect::<HashMap<_, _>>();

    // A new client has nothing to delete
    let deletions = if after == 0 {
        Vec::new()
    } else {
        all::<(Uuid, ItemType)>(
            db,
            "SELECT id, item_type FROM deletions WHERE user_id IS NULL AND revision > ? AND revision <= ?
                ORDER BY revision",
            (page.after, page.until),
        )?
    };

    Ok(api::LibrarySyncResponse {
        cursor: page.until,
        database_id: database_id(db)?,
        has_more,
        artists: artists
            .into_iter()
            .map(|artist| api::SyncArtist {
                id: artist.id,
                name: artist.name,
                sort_name: artist.sort_name,
                cover_id: artist.cover_id,
                created_at: artist.created_at,
            })
            .collect(),
        albums: albums
            .into_iter()
            .map(|album| api::SyncAlbum {
                id: album.id,
                identity: album.identity,
                title: album.title,
                sort_title: album.sort_title,
                artist: album.artist,
                artist_ids: album_artists.get(&album.id).cloned().unwrap_or_default(),
                kind: album.kind.into(),
                date: album.date,
                year: album.year,
                compilation: album.compilation,
                cover_id: album.cover_id,
                created_at: album.created_at,
            })
            .collect(),
        tracks: tracks
            .into_iter()
            .map(|track| {
                let album_artist = album_artists
                    .get(&track.album_id)
                    .and_then(|ids| artist_names.get(ids.first()?))
                    .map_or("", String::as_str);
                let file_name = track_albums
                    .get(&track.album_id)
                    .map(|album| track_file_name(&track, album, album_artist))
                    .unwrap_or_default();
                Ok(api::SyncTrack {
                    id: track.id,
                    identity: track.identity,
                    album_id: track.album_id,
                    title: track.title,
                    sort_title: track.sort_title,
                    artist: track.artist,
                    artist_ids: track_artists.get(&track.id).cloned().unwrap_or_default(),
                    disc: track.disc,
                    track: track.track,
                    duration_ms: track.duration_ms,
                    codec: track.codec.into(),
                    bitrate: track.bitrate,
                    sample_rate: track.sample_rate,
                    channels: track.channels,
                    explicit: track.explicit,
                    cover_id: track.cover_id,
                    metadata: serde_json::from_str(&track.metadata)?,
                    file_name,
                    size: track.size,
                    available: track.path.is_some() && track.missing_at.is_none(),
                    catalog: track.catalog,
                    created_at: track.created_at,
                })
            })
            .collect::<Result<_>>()?,
        deletions: deletions
            .into_iter()
            .map(|(id, item_type)| api::SyncDeletion {
                id,
                item_type: item_type.into(),
            })
            .collect(),
    })
}

/// The linked ids of many rows
fn links(
    db: &Connection,
    (table, owner, item): LinkTable,
    ids: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, Vec<Uuid>>> {
    let mut links = HashMap::<Uuid, Vec<Uuid>>::new();
    for (owner_id, id) in all::<(Uuid, Uuid)>(
        db,
        format!(
            "SELECT {owner}, {item} FROM {table} WHERE {owner} IN ({}) ORDER BY position",
            id_literals(ids)
        ),
        (),
    )? {
        links.entry(owner_id).or_default().push(id);
    }
    Ok(links)
}

// MARK: User data
pub(crate) fn users_sync(req: &Request, ctx: &Context) -> Result<Response> {
    // Only the devices of the user itself
    let user_id = require_own_user(req, &ctx.library)?.id;
    let body = req.parse_body::<api::UserSync>()?;
    match body.limit {
        Some(limit) if limit < 1 => return Err(field_error("limit", "range_min:1").into()),
        Some(limit) if limit > MAX_LIMIT => {
            return Err(field_error("limit", &format!("range_max:{MAX_LIMIT}")).into());
        }
        _ => {}
    }
    let (cursor, client_database_id, limit) = (body.cursor, body.database_id.clone(), body.limit);
    let changes = UserChanges::from_api(user_id, body);
    // Only a sync that sends something waits for the writer
    if changes != UserChanges::default() {
        change(&ctx.library.database, |db, revisions| {
            merge_changes(db, revisions, user_id, changes)
        })?;
    }
    let res = read(&ctx.library.database, |db, current| {
        let after = sync_start(db, cursor, current, client_database_id.as_deref())?;
        // Old clients get everything at once
        let (until, has_more) = match limit {
            Some(limit) => page_end(db, user_id, after, limit, current)?,
            None => (current, false),
        };
        Ok(api::UserSync {
            database_id: Some(database_id(db)?),
            has_more: limit.map(|_| has_more),
            ..changes_between(db, user_id, after, until)?.into_api(until)
        })
    })?;
    Ok(Response::with_json(res))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use bassiemusic_shared::test_utils::{TestClient, json};
    use serde_json::{Value, json};
    use small_web_framework::auth::UserRole;

    use super::*;
    use crate::test_utils::{Client, context, library};

    /// What a client has after a sync
    #[derive(Default)]
    struct Copy {
        items: HashMap<String, Value>,
        deletions: usize,
        cursor: i64,
    }

    /// Get all the pages, and check that nothing comes before what it needs
    fn sync(client: &Client, cursor: i64, limit: i64, after_page: impl Fn(usize)) -> Copy {
        let mut copy = Copy {
            cursor,
            ..Default::default()
        };
        for page in 0.. {
            let cursor = copy.cursor;
            let res = client.get(&format!("/sync/library?cursor={cursor}&limit={limit}"));
            assert_eq!(res.status, Status::Ok);
            let res = json(&res);
            let list = |name: &str| res[name].as_array().unwrap().clone();
            let id = |item: &Value| item["id"].as_str().unwrap().to_string();
            for name in ["artists", "albums", "tracks"] {
                for item in list(name) {
                    let artist_ids = item["artistIds"].as_array().into_iter().flatten();
                    for needed in artist_ids.chain(item.get("albumId")) {
                        let is_known = copy.items.contains_key(needed.as_str().unwrap());
                        assert!(is_known || cursor > 0);
                    }
                    copy.items.insert(id(&item), item);
                }
            }
            for item in list("deletions") {
                copy.items.remove(&id(&item));
                copy.deletions += 1;
            }
            copy.cursor = res["cursor"].as_i64().unwrap();
            if res["hasMore"] == false {
                break;
            }
            assert!(copy.cursor > cursor);
            after_page(page);
        }
        copy
    }

    #[test]
    fn test_library_pages() {
        let library = library().add_music();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        for limit in [1, 2, 3, 1000] {
            let copy = sync(&client, 0, limit, |_| ());
            assert_eq!(copy.items.len(), 7);
            assert_eq!(copy.cursor, library.revision());
            let track = &copy.items[&library.id("tracks", "One").to_string()];
            assert_eq!(
                track["fileName"],
                "Alpha/First/Alpha - First - 01 - One.mp3"
            );
            assert_eq!(track["identity"], "alpha|first|1|1|one");
        }

        // Nothing new, then only what changed
        let cursor = library.revision();
        assert_eq!(sync(&client, cursor, 1000, |_| ()).items.len(), 0);
        library.write_track("Alpha/1.mp3", "Alpha", "First", 1, "One again");
        library.remove("Beta/1.mp3");
        library.scan();
        let copy = sync(&client, cursor, 1000, |_| ());
        assert_eq!(copy.items.len(), 2);
        let track = &copy.items[&library.id("tracks", "Three").to_string()];
        assert_eq!(track["available"], false);
        assert_eq!(track["catalog"], false);

        // Deletions, that a new client does not need
        library.ctx.forget_missing().unwrap();
        assert_eq!(sync(&client, copy.cursor, 1, |_| ()).deletions, 3);
        assert_eq!(sync(&client, 0, 1000, |_| ()).deletions, 0);

        // The server was restored from an older backup
        let copy = sync(&client, 999_999, 1000, |_| ());
        assert_eq!(copy.items.len(), 4);
        assert_eq!(copy.cursor, library.revision());

        // A client of another database, like before the restore of a backup, gets everything
        let cursor = library.revision();
        let res = json(&client.get(&format!("/sync/library?cursor={cursor}&databaseId=other")));
        assert_eq!(res["tracks"].as_array().unwrap().len(), 2);
        assert_eq!(res["deletions"], json!([]));
        let database_id = res["databaseId"].as_str().unwrap();
        let path = format!("/sync/library?cursor={cursor}&databaseId={database_id}");
        assert_eq!(json(&client.get(&path))["tracks"], json!([]));

        for query in ["cursor=-1", "limit=0", "limit=5001", "cursor=x"] {
            let res = client.get(&format!("/sync/library?{query}"));
            assert_eq!(res.status, Status::BadRequest);
        }
    }

    #[test]
    fn test_library_pages_during_changes() {
        let library = library().add_music();
        let ctx = context(&library);
        for track in 1..20 {
            let (path, title) = (format!("Gamma/{track}.mp3"), format!("Track {track}"));
            library.write_track(&path, "Gamma", "Third", track, &title);
        }
        library.scan();
        let client = Client::new(&ctx, UserRole::Normal);
        let copy = sync(&client, 0, 3, |page| match page {
            0 => {
                library.write_track("Gamma/1.mp3", "Gamma", "Third", 1, "Changed");
                library.write_track("Delta/1.mp3", "Delta", "Fourth", 1, "New");
                library.scan();
            }
            2 => {
                library.remove("Gamma/2.mp3");
                library.remove("Beta/1.mp3");
                library.scan();
                library.ctx.forget_missing().unwrap();
            }
            _ => {}
        });

        // The copy is the same as that of a new client
        let fresh = sync(&client, 0, 5000, |_| ());
        assert_eq!(copy.items, fresh.items);
        assert_eq!(copy.cursor, library.revision());
    }

    // MARK: User data
    fn user_sync(client: &Client, cursor: i64, changes: &Value) -> Value {
        let mut body = json!({
            "cursor": cursor, "likes": [], "playlists": [], "plays": [], "deletedPlaylistIds": [],
        });
        for (name, value) in changes.as_object().unwrap() {
            body[name] = value.clone();
        }
        let res = client.post(&format!("/users/{}/sync", client.user.id), &body);
        assert_eq!(res.status, Status::Ok);
        json(&res)
    }

    #[test]
    fn test_like_conflicts() {
        let library = library().add_music();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        let id = library.id("tracks", "One");
        let sync_like = |liked: bool, time: &str| {
            let like =
                json!({ "itemType": "track", "itemId": id, "liked": liked, "updatedAt": time });
            user_sync(&client, 0, &json!({ "likes": [like] }))["likes"][0]["liked"] == true
        };
        // The newest wins, in every order
        assert!(sync_like(true, "2024-01-02T00:00:00Z"));
        assert!(sync_like(false, "2024-01-01T00:00:00Z"));
        assert!(!sync_like(false, "2024-01-03T00:00:00Z"));
        // A clock that is ahead does not win from later changes
        assert!(sync_like(true, "2099-01-01T00:00:00Z"));
        let path = format!("/users/{}/likes", client.user.id);
        let unlike = json!({ "itemType": "track", "itemId": id, "liked": false });
        client.put(&path, &unlike);
        let query = "SELECT COUNT(*) FROM likes WHERE liked = 1";
        assert_eq!(library.count(query), 0);
    }

    #[test]
    fn test_playlist_conflicts() {
        let library = library().add_music();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        let other = Client::new(&ctx, UserRole::Normal);
        let (one, two) = (library.id("tracks", "One"), library.id("tracks", "Two"));
        let id = Uuid::now_v7();
        let playlist = |name: &str, track_ids: &[Uuid], time: &str| {
            json!({ "playlists": [{
                "id": id, "name": name, "public": false, "trackIds": track_ids,
                "createdAt": "2024-01-01T00:00:00Z", "updatedAt": time,
            }] })
        };

        // The newest name wins and the tracks of both are kept, an unknown track is skipped
        let cursor = library.revision();
        let tracks = [one, Uuid::now_v7(), two];
        user_sync(
            &client,
            0,
            &playlist("Two", &tracks, "2024-01-02T00:00:00Z"),
        );
        let older = playlist("One", &[one], "2024-01-01T00:00:00Z");
        let res = user_sync(&client, cursor, &older);
        assert_eq!(res["playlists"][0]["name"], "Two");
        assert_eq!(res["playlists"][0]["trackIds"], json!([one, two]));

        // A client that removed one of the tracks that it got tells which ones it got
        let mut removed = playlist("Two", &[two], "2024-01-03T00:00:00Z");
        removed["playlists"][0]["baseTrackIds"] = json!([one, two]);
        let res = user_sync(&client, 0, &removed);
        assert_eq!(res["playlists"][0]["trackIds"], json!([two]));

        // Another user can not change or delete it
        let mut stolen = playlist("Stolen", &[], "2024-02-01T00:00:00Z");
        stolen["deletedPlaylistIds"] = json!([id]);
        assert_eq!(user_sync(&other, 0, &stolen)["playlists"], json!([]));
        let res = user_sync(&client, 0, &json!({}));
        assert_eq!(res["playlists"][0]["name"], "Two");

        // A deletion wins from every change, and reaches the other clients of the user
        user_sync(&client, 0, &json!({ "deletedPlaylistIds": [id] }));
        let newer = playlist("Back", &[], "2025-01-01T00:00:00Z");
        let res = user_sync(&client, cursor, &newer);
        assert_eq!(res["playlists"], json!([]));
        assert_eq!(res["deletedPlaylistIds"], json!([id]));
        for (client, cursor) in [(&client, 0), (&other, cursor)] {
            let res = user_sync(client, cursor, &json!({}));
            assert_eq!(res["deletedPlaylistIds"], json!([]));
        }
    }

    #[test]
    fn test_only_for_the_own_user() {
        let library = library().add_music();
        let ctx = context(&library);
        let user = Client::new(&ctx, UserRole::Normal);
        let sync = json!({
            "cursor": 0, "likes": [], "playlists": [], "plays": [], "deletedPlaylistIds": [],
        });
        for role in [UserRole::Normal, UserRole::Admin] {
            let other = Client::new(&ctx, role);
            let res = other.post(&format!("/users/{}/sync", user.user.id), &sync);
            assert_eq!(res.status, Status::Forbidden);
        }
    }

    #[test]
    fn test_plays_are_added_once() {
        let library = library().add_music();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        let play = json!({
            "id": Uuid::now_v7(), "trackId": library.id("tracks", "One"),
            "playedAt": "2024-01-01T00:00:00Z",
        });
        let changes = json!({ "plays": [play] });
        for _ in 0..2 {
            let res = user_sync(&client, 0, &changes);
            assert_eq!(res["plays"], changes["plays"]);
        }
        let cursor = user_sync(&client, 0, &json!({}))["cursor"]
            .as_i64()
            .unwrap();
        assert_eq!(user_sync(&client, cursor, &json!({}))["plays"], json!([]));
    }

    #[test]
    fn test_user_pages() {
        let library = library().add_music();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        let track_id = library.id("tracks", "One");
        let plays = (0..5)
            .map(|day| json!({ "id": Uuid::now_v7(), "trackId": track_id, "playedAt": format!("2024-01-0{}T00:00:00Z", day + 1) }))
            .collect::<Vec<_>>();
        let like = json!({ "itemType": "track", "itemId": track_id, "liked": true, "updatedAt": "2024-01-01T00:00:00Z" });
        let all = user_sync(&client, 0, &json!({ "plays": plays, "likes": [like] }));
        // Old clients get everything at once
        assert!(all.get("hasMore").is_none());
        assert_eq!(all["plays"].as_array().unwrap().len(), 5);

        // Pages of two changes until there are no more
        let database_id = all["databaseId"].clone();
        let (mut cursor, mut pages, mut count) = (0, 0, 0);
        loop {
            let page = user_sync(
                &client,
                cursor,
                &json!({ "limit": 2, "databaseId": database_id }),
            );
            count +=
                page["plays"].as_array().unwrap().len() + page["likes"].as_array().unwrap().len();
            cursor = page["cursor"].as_i64().unwrap();
            pages += 1;
            if page["hasMore"] == false {
                break;
            }
        }
        assert_eq!(
            (pages, count, cursor),
            (3, 6, all["cursor"].as_i64().unwrap())
        );

        // A client of another database, like before the restore of a backup, starts again
        let res = user_sync(&client, cursor, &json!({ "databaseId": "other" }));
        assert_eq!(res["plays"].as_array().unwrap().len(), 5);
        assert_eq!(res["databaseId"], database_id);

        for limit in [0, 5001] {
            let body = json!({ "cursor": 0, "likes": [], "playlists": [], "plays": [], "deletedPlaylistIds": [], "limit": limit });
            let res = client.post(&format!("/users/{}/sync", client.user.id), &body);
            assert_eq!(res.status, Status::BadRequest);
        }
    }
}

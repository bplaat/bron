/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;

use jiff::Timestamp;
use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::context::Context;
use crate::controllers::require_own_user;
use crate::database::{all, change};
use crate::models::{IndexQuery, ItemType};
use crate::spotify_import::{ExportFile, import, queued_count};
use crate::user_data::{Like, item_exists, save_like, save_plays};
use crate::{api, queries};

// MARK: Likes
pub(crate) fn users_likes_update(req: &Request, ctx: &Context) -> Result<Response> {
    let user = require_own_user(req, ctx)?;
    let body = req.parse_body::<api::LikeBody>()?;
    let item_type = ItemType::from(body.item_type);
    if !item_exists(&ctx.database, item_type, body.item_id, user.id)? {
        return Err(HttpError::new(Status::NotFound).into());
    }
    change(&ctx.database, |db, revisions| {
        let like = Like {
            item_type,
            item_id: body.item_id,
            liked: body.liked,
            updated_at: revisions.now,
        };
        save_like(db, revisions, user.id, like)
    })?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Plays
pub(crate) fn users_plays(req: &Request, ctx: &Context) -> Result<Response> {
    let user = require_own_user(req, ctx)?;
    let IndexQuery { page, limit, .. } = req.validated_query::<IndexQuery>()?;
    let total = ctx
        .database
        .query_some::<i64>("SELECT COUNT(*) FROM plays WHERE user_id = ?", user.id)?;
    let plays = all::<(Uuid, Uuid, Timestamp)>(
        &ctx.database,
        "SELECT id, track_id, played_at FROM plays WHERE user_id = ? ORDER BY played_at DESC, rowid DESC LIMIT ? OFFSET ?",
        (user.id, limit, (page - 1) * limit),
    )?;
    let track_ids = plays
        .iter()
        .map(|(_, track_id, _)| *track_id)
        .collect::<Vec<_>>();
    let tracks = queries::tracks(ctx, user.id, &track_ids)?;
    // The foreign key makes sure that every play has its track
    let data = plays
        .into_iter()
        .zip(tracks)
        .map(|((id, _, played_at), track)| api::Play {
            id,
            track,
            played_at,
        })
        .collect();
    Ok(Response::with_json(api::PlayIndexResponse {
        pagination: api::Pagination { page, limit, total },
        data,
    }))
}

pub(crate) fn users_plays_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = require_own_user(req, ctx)?;
    let body = req.parse_body::<api::PlaysBody>()?;
    let plays = body.plays.into_iter().map(Into::into).collect();
    change(&ctx.database, |db, revisions| {
        save_plays(db, revisions, user.id, plays)
    })?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Spotify import
/// Also for admins, so they can follow the imports that they did for a user
pub(crate) fn users_spotify_import_show(req: &Request, ctx: &Context) -> Result<Response> {
    let user_id = req.param::<Uuid>("user_id").ok();
    let Some(user_id) = user_id.filter(|id| *id == ctx.user.id || ctx.user.is_admin) else {
        return Err(HttpError::new(Status::Forbidden).into());
    };
    Ok(Response::with_json(api::SpotifyImportStatus {
        queued: queued_count(&ctx.database, user_id)?,
    }))
}

pub(crate) fn users_spotify_import(req: &Request, ctx: &Context) -> Result<Response> {
    let user = require_own_user(req, ctx)?;
    let file = req.parse_body::<ExportFile>()?;
    let result = import(&ctx.database, user.id, file)?;
    // Look up what is not in the library
    if result.queued > 0 {
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("metadata".to_string())
            .spawn(move || {
                if let Err(error) = ctx.sync_metadata() {
                    log::error!("Metadata sync failed: {error:#}");
                }
            })?;
    }
    Ok(Response::with_json(api::SpotifyImportResponse {
        playlists: result.playlists as i64,
        likes: result.likes as i64,
        plays: result.plays as i64,
        queued: result.queued as i64,
    }))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_utils::{Client, TestClient, TestLibrary, json};

    #[test]
    fn test_only_for_the_user() {
        let library = TestLibrary::with_music();
        let user = Client::new(&library.ctx);
        let path = format!("/users/{}", user.user.id);
        let track_id = library.id("tracks", "One");
        let like = json!({ "itemType": "track", "itemId": track_id, "liked": true });
        for other in [Client::new(&library.ctx), Client::admin(&library.ctx)] {
            for res in [
                other.put(&format!("{path}/likes"), &like),
                other.get(&format!("{path}/plays")),
                other.post(&format!("{path}/plays"), &json!({ "plays": [] })),
                other.post(&format!("{path}/spotify-import"), &json!({ "tracks": [] })),
            ] {
                assert_eq!(res.status, Status::Forbidden);
            }
        }
        assert_eq!(library.count("SELECT COUNT(*) FROM likes"), 0);
        // Admins can follow the imports of a user
        let status = |client: Client| client.get(&format!("{path}/spotify-import")).status;
        assert_eq!(status(Client::new(&library.ctx)), Status::Forbidden);
        assert_eq!(status(Client::admin(&library.ctx)), Status::Ok);
    }

    #[test]
    fn test_likes() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let path = format!("/users/{}/likes", client.user.id);
        let like = |item_type: &str, id: Uuid, liked: bool| {
            let body = json!({ "itemType": item_type, "itemId": id, "liked": liked });
            client.put(&path, &body).status
        };
        let track = library.id("tracks", "Two");
        let (album, artist) = (library.id("albums", "First"), library.id("artists", "Beta"));
        assert_eq!(like("track", track, true), Status::NoContent);
        assert_eq!(like("album", album, true), Status::NoContent);
        assert_eq!(like("artist", artist, true), Status::NoContent);
        for list in ["tracks", "albums", "artists"] {
            let res = json(&client.get(&format!("/{list}?liked=true")));
            assert_eq!(res["pagination"]["total"], 1);
            assert_eq!(res["data"][0]["liked"], true);
        }
        assert_eq!(like("track", track, false), Status::NoContent);
        let res = json(&client.get("/tracks?liked=true"));
        assert_eq!(res["pagination"]["total"], 0);
        assert_eq!(like("album", track, true), Status::NotFound);
        assert_eq!(like("library", track, true), Status::NotFound);

        // The private playlist of another user does not exist for this one
        let other = Client::new(&library.ctx);
        let playlist = json(&other.post("/playlists", &json!({ "name": "x", "public": false })));
        let id = playlist["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(like("playlist", id, true), Status::NotFound);
    }

    #[test]
    fn test_plays() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let path = format!("/users/{}/plays", client.user.id);
        let play = |track_id: Uuid| {
            let id = Uuid::now_v7();
            json!({ "id": id, "trackId": track_id, "playedAt": "2099-01-01T00:00:00Z" })
        };
        // Sending them again changes nothing, and unknown tracks are skipped
        let body = json!({ "plays": [play(library.id("tracks", "One")), play(Uuid::now_v7())] });
        for _ in 0..2 {
            assert_eq!(client.post(&path, &body).status, Status::NoContent);
        }
        let plays = json(&client.get(&path));
        assert_eq!(plays["pagination"]["total"], 1);
        assert_eq!(plays["data"][0]["track"]["playCount"], 1);
        let played_at = plays["data"][0]["playedAt"].as_str().unwrap();
        assert!(played_at.parse::<Timestamp>().unwrap() <= Timestamp::now());
    }
}

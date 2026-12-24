/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;

use anyhow::Result;
use small_http::{Request, Response, Status};
use uuid::Uuid;

use crate::api;
use crate::context::{Context, User};
use crate::controllers::library::list_response;
use crate::controllers::{field_error, parse_body, parse_index_query};
use crate::database::{Revisions, all, change, id_literal, id_literals};
use crate::library::delete;
use crate::models::playlist::policies;
use crate::models::{ItemType, Playlist, Sort};
use crate::queries::{self, ListQuery, escape_like};
use crate::user_data::{
    MAX_TRACKS, find_playlist, is_valid_playlist_name, playlist_track_ids, save_playlist,
};

// MARK: Handlers
pub(crate) fn playlists_index(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let query = parse_index_query!(req);
    if !matches!(query.sort, Sort::Default) {
        return Ok(Response::with_status(Status::BadRequest));
    }
    let mut list = playlist_list(user.id, &query.q);
    if query.liked {
        list.liked(ItemType::Playlist, user.id);
        list.order = "l.updated_at DESC, l.rowid DESC".to_string();
    }
    list_response!(ctx, query, list, PlaylistIndexResponse, |ids: &[Uuid]| {
        queries::playlists(ctx, user.id, ids)
    })
}

/// The playlists that a user can see, their own first
pub(crate) fn playlist_list(user_id: Uuid, query: &str) -> ListQuery {
    let user_id = id_literal(user_id);
    let mut list = ListQuery::new("playlists p", "p.id");
    list.conditions
        .push(format!("(p.user_id = {user_id} OR p.public = 1)"));
    for word in query.split_whitespace() {
        list.conditions
            .push("p.name LIKE ? ESCAPE '\\'".to_string());
        list.params.push(format!("%{}%", escape_like(word)).into());
    }
    list.order = format!("p.user_id != {user_id}, p.name COLLATE NOCASE, p.id");
    list
}

pub(crate) fn playlists_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let body = parse_body!(req, api::PlaylistBody);
    if let Some(res) = validate_name(&body.name) {
        return Ok(res);
    }
    let track_ids = body.track_ids.unwrap_or_default();
    let id = Uuid::now_v7();
    change_tracks(ctx, id, &track_ids, |db, revisions| {
        let playlist = Playlist {
            id,
            user_id: user.id,
            name: body.name.trim().to_string(),
            public: body.public,
            revision: 0,
            created_at: revisions.now,
            updated_at: revisions.now,
        };
        save_playlist(db, revisions, playlist, Some(&track_ids))
    })
}

pub(crate) fn playlists_show(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.user;
    let playlist = match require_playlist(req, ctx, policies::can_show)? {
        Ok(playlist) => playlist,
        Err(res) => return Ok(res),
    };
    let track_ids = playlist_track_ids(&ctx.database, playlist.id)?;
    let Some(playlist) = queries::playlists(ctx, user.id, &[playlist.id])?.pop() else {
        return Ok(Response::with_status(Status::NotFound));
    };
    Ok(Response::with_json(api::PlaylistResponse {
        playlist,
        tracks: queries::tracks(ctx, user.id, &track_ids)?,
    }))
}

pub(crate) fn playlists_update(req: &Request, ctx: &Context) -> Result<Response> {
    let playlist = match require_playlist(req, ctx, policies::can_update)? {
        Ok(playlist) => playlist,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::PlaylistBody);
    if let Some(res) = validate_name(&body.name) {
        return Ok(res);
    }
    let track_ids = body.track_ids.as_deref();
    change_tracks(
        ctx,
        playlist.id,
        track_ids.unwrap_or_default(),
        |db, revisions| {
            let playlist = Playlist {
                name: body.name.trim().to_string(),
                public: body.public,
                updated_at: revisions.now,
                ..playlist
            };
            save_playlist(db, revisions, playlist, track_ids)
        },
    )
}

pub(crate) fn playlists_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let playlist = match require_playlist(req, ctx, policies::can_update)? {
        Ok(playlist) => playlist,
        Err(res) => return Ok(res),
    };
    change(&ctx.database, |db, revisions| {
        delete(
            db,
            revisions,
            ItemType::Playlist,
            playlist.id,
            Some(playlist.user_id),
        )
    })?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn playlists_add_tracks(req: &Request, ctx: &Context) -> Result<Response> {
    let playlist = match require_playlist(req, ctx, policies::can_update)? {
        Ok(playlist) => playlist,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::TrackIdsBody);
    change_tracks(ctx, playlist.id, &body.track_ids, |db, revisions| {
        // It can have changed in the meantime
        let Some(playlist) = find_playlist(db, playlist.id)? else {
            return Ok(());
        };
        let mut track_ids = playlist_track_ids(db, playlist.id)?;
        track_ids.extend(&body.track_ids);
        track_ids.truncate(MAX_TRACKS);
        let playlist = Playlist {
            updated_at: revisions.now,
            ..playlist
        };
        save_playlist(db, revisions, playlist, Some(&track_ids))
    })
}

// MARK: Utils
fn validate_name(name: &str) -> Option<Response> {
    if name.trim().is_empty() {
        Some(field_error("name", "required"))
    } else if !is_valid_playlist_name(name) {
        Some(field_error("name", "length_max:128"))
    } else {
        None
    }
}

/// Check the track ids of a body, change the playlist and answer with it
fn change_tracks(
    ctx: &Context,
    id: Uuid,
    track_ids: &[Uuid],
    operation: impl FnOnce(&bsql::Connection, &mut Revisions) -> Result<()>,
) -> Result<Response> {
    if track_ids.len() > MAX_TRACKS {
        return Ok(field_error("trackIds", &format!("length_max:{MAX_TRACKS}")));
    }
    let known = all::<Uuid>(
        &ctx.database,
        format!(
            "SELECT id FROM tracks WHERE id IN ({})",
            id_literals(track_ids.iter().copied())
        ),
        (),
    )?
    .into_iter()
    .collect::<HashSet<_>>();
    if !track_ids.iter().all(|id| known.contains(id)) {
        return Ok(field_error("trackIds", "not_found"));
    }
    change(&ctx.database, operation)?;
    Ok(match queries::playlists(ctx, ctx.user.id, &[id])?.pop() {
        Some(playlist) => Response::with_json(playlist),
        None => Response::with_status(Status::NotFound),
    })
}

fn require_playlist(
    req: &Request,
    ctx: &Context,
    policy: fn(&User, &Playlist) -> bool,
) -> Result<Result<Playlist, Response>> {
    let playlist = match super::parse_path_id(req, "playlist_id") {
        Some(id) => find_playlist(&ctx.database, id)?,
        None => None,
    };
    Ok(match playlist {
        Some(playlist) if policy(&ctx.user, &playlist) => Ok(playlist),
        Some(_) => Err(Response::with_status(Status::Forbidden)),
        None => Err(Response::with_status(Status::NotFound)),
    })
}

// MARK: Tests
#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;
    use crate::test_utils::{Client, TestClient, TestLibrary, json};

    #[test]
    fn test_playlists() {
        let library = TestLibrary::with_music();
        let client = Client::new(&library.ctx);
        let (one, two) = (library.id("tracks", "One"), library.id("tracks", "Two"));

        let body = json!({ "name": " Mix ", "public": false, "trackIds": [two, one, two] });
        let playlist = json(&client.post("/playlists", &body));
        assert_eq!(playlist["name"], "Mix");
        assert_eq!(playlist["trackCount"], 3);
        let path = format!("/playlists/{}", playlist["id"].as_str().unwrap());
        let titles = || {
            json(&client.get(&path))["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|track| track["title"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(), ["Two", "One", "Two"]);

        // Without tracks they are kept
        client.put(&path, &json!({ "name": "Other", "public": true }));
        assert_eq!(titles().len(), 3);
        client.post(&format!("{path}/tracks"), &json!({ "trackIds": [one] }));
        assert_eq!(titles(), ["Two", "One", "Two", "One"]);
        let body = json!({ "name": "Other", "public": true, "trackIds": [one] });
        client.put(&path, &body);
        assert_eq!(titles(), ["One"]);

        // A missing track stays in it, so an edit does not lose it
        library.remove("Alpha/1.mp3");
        library.scan();
        let playlist = json(&client.get(&path));
        assert_eq!(playlist["tracks"][0]["available"], false);

        for body in [
            json!({ "name": "", "public": false }),
            json!({ "name": "x".repeat(129), "public": false }),
            json!({ "name": "x", "public": false, "trackIds": [Uuid::now_v7()] }),
            json!({ "name": "x" }),
        ] {
            assert_eq!(client.post("/playlists", &body).status, Status::BadRequest);
            assert_eq!(client.put(&path, &body).status, Status::BadRequest);
        }

        assert_eq!(client.delete(&path).status, Status::NoContent);
        assert_eq!(client.get(&path).status, Status::NotFound);
        assert_eq!(library.count("SELECT COUNT(*) FROM deletions"), 1);
    }

    #[test]
    fn test_playlists_of_others() {
        let library = TestLibrary::with_music();
        let owner = Client::new(&library.ctx);
        let other = Client::new(&library.ctx);
        let create = |public: bool| {
            let body = json!({ "name": "Mix", "public": public });
            let playlist = json(&owner.post("/playlists", &body));
            format!("/playlists/{}", playlist["id"].as_str().unwrap())
        };
        let (private, public) = (create(false), create(true));

        assert_eq!(other.get(&private).status, Status::Forbidden);
        assert_eq!(other.get(&public).status, Status::Ok);
        assert_eq!(json(&other.get("/playlists"))["pagination"]["total"], 1);
        assert_eq!(json(&owner.get("/playlists"))["pagination"]["total"], 2);
        let body = json!({ "name": "Stolen", "public": true });
        for path in [&private, &public] {
            assert_eq!(other.put(path, &body).status, Status::Forbidden);
            assert_eq!(other.delete(path).status, Status::Forbidden);
            let res = other.post(&format!("{path}/tracks"), &json!({ "trackIds": [] }));
            assert_eq!(res.status, Status::Forbidden);
        }
    }
}

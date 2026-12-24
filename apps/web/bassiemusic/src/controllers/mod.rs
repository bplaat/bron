/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bassiemusic_shared::api;
use bassiemusic_shared::controllers::media;
use jiff::Timestamp;
use serde::Deserialize;
use small_http::{Request, Response, Status};

use crate::context::Context;
use crate::media_token;

pub(crate) mod sync;

pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "BassieMusic API v",
        env!("CARGO_PKG_VERSION")
    )))
}

pub(crate) fn info(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_json(api::Info {
        name: "BassieMusic".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }))
}

// MARK: Media
pub(crate) fn media_token_show(_: &Request, ctx: &Context) -> Result<Response> {
    let Some(session) = &ctx.auth.session else {
        return Ok(Response::with_status(Status::Unauthorized));
    };
    let (token, expires_at) = media_token::create(session, Timestamp::now())?;
    Ok(Response::with_json(api::MediaTokenResponse {
        token,
        expires_at,
    }))
}

pub(crate) fn tracks_file(req: &Request, ctx: &Context) -> Result<Response> {
    if !can_get_media(req, ctx)? {
        return Ok(Response::with_status(Status::Unauthorized));
    }
    media::tracks_file(req, &ctx.library)
}

pub(crate) fn covers_show(req: &Request, ctx: &Context) -> Result<Response> {
    if !can_get_media(req, ctx)? {
        return Ok(Response::with_status(Status::Unauthorized));
    }
    media::covers_show(req, &ctx.library)
}

/// Whether a request has a session or a media token
fn can_get_media(req: &Request, ctx: &Context) -> Result<bool> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Query {
        token: String,
    }
    if ctx.auth.user.is_some() {
        return Ok(true);
    }
    let query = serde_urlencoded::from_str::<Query>(req.url.query().unwrap_or_default());
    media_token::is_valid(
        &ctx.auth.database,
        &query.unwrap_or_default().token,
        Timestamp::now(),
    )
}

// MARK: Tests
#[cfg(test)]
mod test {
    use bassiemusic_shared::samples::cover;
    use bassiemusic_shared::test_utils::{TestClient, json};
    use serde_json::json;
    use small_auth::UserRole;
    use small_http::Method;

    use super::*;
    use crate::test_utils::{Client, context, library};

    #[test]
    fn test_all_routes_need_a_user() {
        let router = crate::router(context(&library())).build();
        for (method, path) in [
            (Method::Get, "/info"),
            (Method::Get, "/home"),
            (Method::Get, "/search"),
            (Method::Get, "/artists"),
            (Method::Get, "/artists/ID"),
            (Method::Get, "/albums"),
            (Method::Get, "/albums/ID"),
            (Method::Get, "/tracks"),
            (Method::Get, "/tracks/ID"),
            (Method::Get, "/tracks/ID/file"),
            (Method::Get, "/covers/ID"),
            (Method::Get, "/genres"),
            (Method::Get, "/genres/ID"),
            (Method::Get, "/media-token"),
            (Method::Get, "/library"),
            (Method::Post, "/library/scan"),
            (Method::Delete, "/library/missing"),
            (Method::Get, "/playlists"),
            (Method::Post, "/playlists"),
            (Method::Get, "/playlists/ID"),
            (Method::Put, "/playlists/ID"),
            (Method::Delete, "/playlists/ID"),
            (Method::Post, "/playlists/ID/tracks"),
            (Method::Get, "/users"),
            (Method::Get, "/users/ID"),
            (Method::Put, "/users/ID/likes"),
            (Method::Get, "/users/ID/plays"),
            (Method::Post, "/users/ID/plays"),
            (Method::Get, "/sync/library"),
            (Method::Post, "/users/ID/sync"),
        ] {
            let path = path.replace("ID", "00000000-0000-0000-0000-000000000000");
            for token in ["", "Bearer wrong"] {
                let url = format!("http://localhost/api{path}");
                let req = Request::with_method_and_url(method, url).header("Authorization", token);
                assert_eq!(router.handle(&req).status, Status::Unauthorized, "{path}");
            }
        }
    }

    #[test]
    fn test_media_token_is_only_for_media() {
        let library = library().add_music();
        library.write("Alpha/cover.jpg", cover([1, 2, 3]).unwrap());
        library.scan();
        let ctx = context(&library);
        let client = Client::new(&ctx, UserRole::Normal);
        let media_token = |client: &Client| {
            let res = json(&client.get("/media-token"));
            res["token"].as_str().unwrap().to_string()
        };
        let token = media_token(&client);
        let get = |path: &str, token: &str| {
            let separator = if path.contains('?') { '&' } else { '?' };
            let url = format!("http://localhost/api{path}{separator}token={token}");
            client.router.handle(&Request::get(url)).status
        };
        let cover_id = library
            .ctx
            .database
            .query_some::<String>("SELECT cover_id FROM images", ())
            .unwrap();
        let file = format!("/tracks/{}/file", library.id("tracks", "One"));
        let cover = format!("/covers/{cover_id}?size=128");
        for path in [&file, &cover] {
            assert_eq!(get(path, &token), Status::Ok);
            // The token of the session is not a media token
            for wrong in ["", &token[..token.len() - 2], &client.token] {
                assert_eq!(get(path, wrong), Status::Unauthorized);
            }
        }
        for path in [
            "/tracks",
            "/media-token",
            "/library",
            "/sync/library",
            "/users",
        ] {
            assert_eq!(get(path, &token), Status::Unauthorized);
            let req = Request::get(format!("http://localhost/api{path}"))
                .header("Authorization", format!("Bearer {token}"));
            assert_eq!(client.router.handle(&req).status, Status::Unauthorized);
        }

        // It ends with the session
        let logout = client.send(Request::post("http://localhost/api/auth/logout"));
        assert_eq!(logout.status, Status::NoContent);
        assert_eq!(get(&file, &token), Status::Unauthorized);

        // And with the user
        let deleted = Client::new(&ctx, UserRole::Normal);
        let token = media_token(&deleted);
        assert_eq!(get(&file, &token), Status::Ok);
        let admin = Client::new(&ctx, UserRole::Admin);
        admin.delete(&format!("/users/{}", deleted.user.id));
        assert_eq!(get(&file, &token), Status::Unauthorized);
    }

    #[test]
    fn test_only_admins_manage_the_library_and_users() {
        let library = library().add_music();
        let ctx = context(&library);
        let user = Client::new(&ctx, UserRole::Normal);
        let admin = Client::new(&ctx, UserRole::Admin);
        let forget_missing = |client: &Client| client.delete("/library/missing").status;
        assert_eq!(forget_missing(&user), Status::Forbidden);
        assert_eq!(forget_missing(&admin), Status::NoContent);

        let mut body = json(&user.get(&format!("/users/{}", user.user.id)));
        body["role"] = json!("admin");
        user.put(&format!("/users/{}", user.user.id), &body);
        assert_eq!(forget_missing(&user), Status::Forbidden);
    }

    #[test]
    fn test_playlists_have_the_name_of_their_owner() {
        let library = library();
        let ctx = context(&library);
        let user = Client::new(&ctx, UserRole::Normal);
        user.post(
            "/playlists",
            &json!({ "name": "Shared", "public": true, "trackIds": [] }),
        );
        let other = Client::new(&ctx, UserRole::Normal);
        let playlists = json(&other.get("/playlists"));
        assert_eq!(playlists["data"][0]["userName"], "Test User");

        // The data of a user goes with the user
        let admin = Client::new(&ctx, UserRole::Admin);
        admin.delete(&format!("/users/{}", user.user.id));
        assert_eq!(library.count("SELECT COUNT(*) FROM playlists"), 0);
    }

    #[test]
    fn test_the_desktop_routes_are_not_on_the_server() {
        let user = Client::new(&context(&library()), UserRole::Admin);
        assert_eq!(user.get("/desktop").status, Status::NotFound);
    }
}

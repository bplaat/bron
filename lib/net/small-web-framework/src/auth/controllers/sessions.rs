/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::{execute_args, preprocess_fts_query, query_args};
use jiff::Timestamp;
use small_http::{HttpError, Request, Response, Status};
use uuid::Uuid;

use crate::auth::controllers::users::find_target_user;
use crate::auth::models::session::{Session, policies};
use crate::auth::models::user::{User, UserRole, policies as user_policies};
use crate::auth::{Auth, api};
use crate::{IndexQuery, RequestExt, authorize};

/// The columns of the sessions_fts table, which searches can filter on like `ip_city:Amsterdam`
const SEARCH_COLUMNS: [&str; 5] = [
    "ip_address",
    "ip_country",
    "ip_city",
    "client_name",
    "client_os",
];

// MARK: Handlers
pub(crate) fn sessions_index(req: &Request, ctx: &Auth) -> Result<Response> {
    authorize(policies::can_index(ctx.require_user()?))?;
    let query = req.validated_query::<IndexQuery>()?;
    let (total, sessions) = list_all_sessions(ctx, &query)?;
    Ok(Response::with_json(api::SessionIndexResponse {
        pagination: query.pagination(total),
        data: sessions,
    }))
}

pub(crate) fn sessions_show(req: &Request, ctx: &Auth) -> Result<Response> {
    let session = find_session(req, ctx, policies::can_show)?;
    Ok(Response::with_json(api::Session::from(session)))
}

pub(crate) fn sessions_delete(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = ctx.require_user()?;
    let session = find_session(req, ctx, policies::can_delete)?;
    if auth_user.role == UserRole::Admin {
        ctx.database
            .execute("DELETE FROM sessions WHERE id = ?", session.id)?;
    } else {
        let now = Timestamp::now();
        execute_args!(
            ctx.database,
            "UPDATE sessions SET expires_at = :now, updated_at = :now WHERE id = :id",
            Args {
                now: now,
                id: session.id
            }
        )?;
    }

    // Success response
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn users_sessions(req: &Request, ctx: &Auth) -> Result<Response> {
    sessions_for_user(req, ctx)
}

// MARK: Utils
fn list_sessions(
    ctx: &Auth,
    user_id: Uuid,
    query: &IndexQuery,
) -> Result<(i64, Vec<api::Session>)> {
    let now = Timestamp::now();
    let offset = query.offset();
    if let Some(q) = query.search() {
        let fts_query = preprocess_fts_query(q, &SEARCH_COLUMNS);
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ? AND id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH ?)",
            (user_id, now, fts_query.clone()),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE user_id = :user_id AND expires_at > :now AND id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH :fts_query) ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { user_id: user_id, now: now, fts_query: fts_query, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    } else {
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE user_id = ? AND expires_at > ?",
            (user_id, now),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE user_id = :user_id AND expires_at > :now ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { user_id: user_id, now: now, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    }
}

fn list_all_sessions(ctx: &Auth, query: &IndexQuery) -> Result<(i64, Vec<api::Session>)> {
    let offset = query.offset();
    if let Some(q) = query.search() {
        let fts_query = preprocess_fts_query(q, &SEARCH_COLUMNS);
        let total = ctx.database.query_some::<i64>(
            "SELECT COUNT(id) FROM sessions WHERE id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH ?)",
            fts_query.clone(),
        )?;
        let sessions = query_args!(
            Session, ctx.database,
            format!("SELECT {} FROM sessions WHERE id IN (SELECT id FROM sessions_fts WHERE sessions_fts MATCH :fts_query) ORDER BY created_at DESC LIMIT :limit OFFSET :offset", Session::columns()),
            Args { fts_query: fts_query, limit: query.limit, offset: offset }
        )?.map(|r| r.map(Into::into)).collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    } else {
        let total = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM sessions", ())?;
        let sessions = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions ORDER BY created_at DESC LIMIT :limit OFFSET :offset",
                Session::columns()
            ),
            Args {
                limit: query.limit,
                offset: offset
            }
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
        Ok((total, sessions))
    }
}

fn sessions_for_user(req: &Request, ctx: &Auth) -> Result<Response> {
    ctx.require_user()?;
    let query = req.validated_query::<IndexQuery>()?;
    let user = find_target_user(req, ctx, user_policies::can_show)?;
    let (total, sessions) = list_sessions(ctx, user.id, &query)?;
    Ok(Response::with_json(api::SessionIndexResponse {
        pagination: query.pagination(total),
        data: sessions,
    }))
}

/// Get the session of the `session_id` path parameter when the authed user passes the policy
fn find_session(req: &Request, ctx: &Auth, policy: fn(&User, &Session) -> bool) -> Result<Session> {
    let auth_user = ctx.require_user()?;
    let session = ctx
        .database
        .query::<Session>(
            format!(
                "SELECT {} FROM sessions WHERE id = ? LIMIT 1",
                Session::columns()
            ),
            req.param::<Uuid>("session_id")?,
        )?
        .next()
        .transpose()?
        .ok_or(HttpError::new(Status::NotFound))?;
    authorize(policy(auth_user, &session))?;
    Ok(session)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use std::time::Duration;

    use super::*;
    use crate::auth::crypto::hash_token;
    use crate::auth::test_utils::{
        create_test_user_with_session_and_role, insert_test_session, insert_test_user, router,
    };

    #[test]
    fn test_sessions_index_search() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_user1, token1) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user2 = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");

        // Session with recognizable client_name and country
        ctx.insert_session(Session {
            user_id: user2.id,
            token_hash: hash_token("token-jane"),
            ip_address: "1.2.3.4".to_string(),
            ip_country: Some("Netherlands".to_string()),
            client_name: Some("Firefox".to_string()),
            expires_at: Timestamp::now()
                + Duration::from_secs(crate::auth::consts::SESSION_EXPIRY_SECONDS),
            ..Default::default()
        })
        .unwrap();
        // Session with different client
        ctx.insert_session(Session {
            user_id: user2.id,
            token_hash: hash_token("token-jane2"),
            ip_address: "5.6.7.8".to_string(),
            client_name: Some("Chrome".to_string()),
            expires_at: Timestamp::now()
                + Duration::from_secs(crate::auth::consts::SESSION_EXPIRY_SECONDS),
            ..Default::default()
        })
        .unwrap();

        // Search by client_name
        let res = router
            .handle(&Request::get("http://localhost/api/sessions?q=Firefox").bearer_auth(&token1));
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].client.name, Some("Firefox".to_string()));

        // Search by ip_country
        let res = router.handle(
            &Request::get("http://localhost/api/sessions?q=Netherlands").bearer_auth(&token1),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].ip.country, Some("Netherlands".to_string()));
    }

    #[test]
    fn test_sessions_index_admin() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_user1, token1) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user2 = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        insert_test_session(&ctx, user2.id, "token-jane");

        let res =
            router.handle(&Request::get("http://localhost/api/sessions").bearer_auth(&token1));
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 2);
    }

    #[test]
    fn test_sessions_index_forbidden_for_normal_user() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token1) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);

        // Normal user gets Forbidden on /api/sessions
        let res =
            router.handle(&Request::get("http://localhost/api/sessions").bearer_auth(&token1));
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_sessions_show_admin() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token_admin) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        let session = insert_test_session(&ctx, user.id, "token-jane");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/sessions/{}", session.id))
                .bearer_auth(&token_admin),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::Session>(&res.body).unwrap();
        assert_eq!(response.id, session.id);
    }

    #[test]
    fn test_sessions_show_own_session() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let session = insert_test_session(&ctx, user.id, "token-other");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/sessions/{}", session.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::Session>(&res.body).unwrap();
        assert_eq!(response.id, session.id);
    }

    #[test]
    fn test_sessions_show_forbidden() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token_user1) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let user2 = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        let session2 = insert_test_session(&ctx, user2.id, "token-jane");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/sessions/{}", session2.id))
                .bearer_auth(&token_user1),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_sessions_delete_revokes_session() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let session = insert_test_session(&ctx, user.id, "token-to-revoke");

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/sessions/{}", session.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NoContent);

        // Verify session is retained but expired
        let revoked = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions WHERE id = :id LIMIT 1",
                Session::columns()
            ),
            Args { id: session.id }
        )
        .unwrap()
        .next()
        .map(|r| r.unwrap());
        let revoked = revoked.expect("Session history should be retained");
        assert!(revoked.expires_at <= Timestamp::now());
        assert!(revoked.updated_at >= session.updated_at);
    }

    #[test]
    fn test_sessions_delete_admin_deletes_session() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        let session = insert_test_session(&ctx, user.id, "token-to-delete");

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/sessions/{}", session.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NoContent);
        let count = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM sessions WHERE id = ?", session.id)
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_sessions_delete_forbidden() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token_user1) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let user2 = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        let session2 = insert_test_session(&ctx, user2.id, "token-jane");

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/sessions/{}", session2.id))
                .bearer_auth(&token_user1),
        );
        assert_eq!(res.status, Status::Forbidden);

        // Verify session still exists
        let existing = query_args!(
            Session,
            ctx.database,
            format!(
                "SELECT {} FROM sessions WHERE id = :id LIMIT 1",
                Session::columns()
            ),
            Args { id: session2.id }
        )
        .unwrap()
        .next()
        .map(|r| r.unwrap());
        assert!(existing.is_some());
    }

    #[test]
    fn test_users_sessions_admin() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token_admin) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "Jane", "Doe", "jane@example.com");
        for i in 0..2 {
            insert_test_session(&ctx, user.id, &format!("token-jane-{i}"));
        }

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/sessions", user.id))
                .bearer_auth(&token_admin),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 2);
        assert!(response.data.iter().all(|s| s.user_id == user.id));
    }

    #[test]
    fn test_users_sessions_own() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        insert_test_session(&ctx, user.id, "token-second");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/sessions", user.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 2);
    }

    #[test]
    fn test_users_sessions_forbidden() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token_user1) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let (user2, _) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/sessions", user2.id))
                .bearer_auth(&token_user1),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_users_sessions_not_found() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/sessions",
                Uuid::now_v7()
            ))
            .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_users_sessions_filters_expired() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);

        // Expired session - can't use insert_test_session since it sets a future expiry
        ctx.insert_session(Session {
            user_id: user.id,
            token_hash: hash_token("token-expired"),
            expires_at: Timestamp::now() - Duration::from_secs(3600),
            ..Default::default()
        })
        .unwrap();

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/sessions", user.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::SessionIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert!(response.data.iter().all(|s| s.user_id == user.id));
    }
}

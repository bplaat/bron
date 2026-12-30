/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::execute_args;
use small_http::{Request, Response, Status};
use small_web_framework::{find_target_user, policies};

use crate::api;
use crate::context::Context;
use crate::controllers::{parse_body, parse_index_query};
use crate::models::note::{FILTER_ARCHIVED, FILTER_NORMAL, FILTER_PINNED, FILTER_TRASHED};

// MARK: Handlers
pub(crate) fn users_notes(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_filtered(req, ctx, FILTER_NORMAL)
}

pub(crate) fn users_notes_pinned(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_filtered(req, ctx, FILTER_PINNED)
}

pub(crate) fn users_notes_archived(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_filtered(req, ctx, FILTER_ARCHIVED)
}

pub(crate) fn users_notes_trashed(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_filtered(req, ctx, FILTER_TRASHED)
}

pub(crate) fn users_notes_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };

    let body = parse_body!(
        req,
        api::NoteCreateBody,
        crate::controllers::notes::NoteCreateBody
    );

    let note = crate::controllers::notes::insert_note(
        ctx,
        user.id,
        body.title,
        body.body,
        body.is_pinned.unwrap_or(false),
    )?;

    Ok(Response::with_status(Status::Created).json(api::Note::from(note)))
}

pub(crate) fn users_notes_reorder(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_reorder_handler(req, ctx, FILTER_NORMAL)
}

pub(crate) fn users_notes_pinned_reorder(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_reorder_handler(req, ctx, FILTER_PINNED)
}

pub(crate) fn users_notes_archived_reorder(req: &Request, ctx: &Context) -> Result<Response> {
    users_notes_reorder_handler(req, ctx, FILTER_ARCHIVED)
}

pub(crate) fn users_notes_trashed_clear(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };

    execute_args!(
        ctx.database,
        "DELETE FROM notes WHERE is_trashed = 1 AND user_id = :user_id",
        Args { user_id: user.id }
    )?;

    Ok(Response::with_status(Status::NoContent))
}

fn users_notes_reorder_handler(req: &Request, ctx: &Context, filter: &str) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };

    let body = match req.parse_body::<api::NoteReorderBody>() {
        Ok(body) => body,
        Err(e) => return Ok(e.into()),
    };
    crate::controllers::notes::notes_reorder_for(ctx, &user, &body.ids, filter)?;
    Ok(Response::with_status(Status::NoContent))
}

fn users_notes_filtered(req: &Request, ctx: &Context, filter: &str) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, policies::can_show)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };

    let query = parse_index_query!(req);
    let (total, notes) =
        crate::controllers::notes::fetch_notes_page(ctx, filter, Some(user.id), &query)?;

    Ok(Response::with_json(api::NoteIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: notes,
    }))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use small_web_framework::UserRole;

    use super::*;
    use crate::context::DatabaseHelpers;
    use crate::models::Note;
    use crate::router;
    use crate::test_utils::{
        create_test_user_with_session, create_test_user_with_session_and_role, insert_test_note,
    };

    #[test]
    fn test_users_notes() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        // User should have no notes initially
        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/notes", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        assert!(
            serde_json::from_slice::<api::NoteIndexResponse>(&res.body)
                .unwrap()
                .data
                .is_empty()
        );

        let note = insert_test_note(&ctx, user.id, None, "My first note");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/notes", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let notes = serde_json::from_slice::<api::NoteIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].body, "My first note");
        assert_eq!(notes[0].user_id, note.user_id);
    }

    #[test]
    fn test_users_notes_excludes_pinned_and_archived() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        insert_test_note(&ctx, user.id, None, "Regular");
        ctx.database
            .insert_note(Note {
                user_id: user.id,
                body: "Pinned".to_string(),
                is_pinned: true,
                ..Default::default()
            })
            .unwrap();
        ctx.database
            .insert_note(Note {
                user_id: user.id,
                body: "Archived".to_string(),
                is_archived: true,
                ..Default::default()
            })
            .unwrap();

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/notes", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].body, "Regular");
    }

    #[test]
    fn test_users_notes_pagination() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        for i in 1..=30 {
            insert_test_note(&ctx, user.id, None, &format!("Note {i}"));
        }

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes?limit=10&page=1",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 10);
        assert_eq!(response.pagination.page, 1);
        assert_eq!(response.pagination.limit, 10);
        assert_eq!(response.pagination.total, 30);

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes?limit=10&page=2",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 10);
        assert_eq!(response.pagination.page, 2);
    }

    #[test]
    fn test_users_notes_search() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        insert_test_note(&ctx, user.id, None, "Meeting notes from today");
        insert_test_note(&ctx, user.id, None, "Shopping list for tomorrow");

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes?q=meeting",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].body, "Meeting notes from today");
    }

    #[test]
    fn test_users_notes_search_by_title() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        insert_test_note(&ctx, user.id, Some("ProjectBeta"), "Some content");
        insert_test_note(&ctx, user.id, None, "Other content");

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes?q=ProjectBeta",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].title, Some("ProjectBeta".to_string()));
    }

    #[test]
    fn test_users_notes_admin_can_see_any_user_notes() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_admin, admin_token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let (user, _) = create_test_user_with_session(&ctx);

        insert_test_note(&ctx, user.id, None, "User's private note");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/notes", user.id))
                .header("Authorization", format!("Bearer {admin_token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let notes = serde_json::from_slice::<api::NoteIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].body, "User's private note");
    }

    #[test]
    fn test_users_notes_normal_user_cannot_see_other_notes() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_user1, user1_token) = create_test_user_with_session(&ctx);
        let (user2, _) = create_test_user_with_session(&ctx);

        insert_test_note(&ctx, user2.id, None, "User2's private note");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/notes", user2.id))
                .header("Authorization", format!("Bearer {user1_token}")),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_users_notes_not_found() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes",
                uuid::Uuid::now_v7()
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_users_notes_pinned() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        ctx.database
            .insert_note(Note {
                user_id: user.id,
                title: Some("User Pinned Note".to_string()),
                body: "User's pinned note".to_string(),
                is_pinned: true,
                ..Default::default()
            })
            .unwrap();
        insert_test_note(
            &ctx,
            user.id,
            Some("User Unpinned Note"),
            "User's unpinned note",
        );

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes/pinned",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert!(response.data[0].is_pinned);
    }

    #[test]
    fn test_users_notes_archived() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        ctx.database
            .insert_note(Note {
                user_id: user.id,
                title: Some("User Archived Note".to_string()),
                body: "User's archived note".to_string(),
                is_archived: true,
                ..Default::default()
            })
            .unwrap();
        insert_test_note(
            &ctx,
            user.id,
            Some("User Active Note"),
            "User's active note",
        );

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes/archived",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert!(response.data[0].is_archived);
    }

    #[test]
    fn test_users_notes_trashed() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        ctx.database
            .insert_note(Note {
                user_id: user.id,
                title: Some("User Trashed Note".to_string()),
                body: "User's trashed note".to_string(),
                is_trashed: true,
                ..Default::default()
            })
            .unwrap();
        insert_test_note(&ctx, user.id, Some("User Kept Note"), "User's kept note");

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/notes/trashed",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::NoteIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert!(response.data[0].is_trashed);
    }
}

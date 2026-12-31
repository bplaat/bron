/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::Connection;
use jiff::Timestamp;
use small_web_framework::auth::{find_target_user, policies};
use small_web_framework::field_error;
use small_web_framework::prelude::*;
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::{Context, DatabaseHelpers};
use crate::controllers::notes::{NoteCreateBody, category_filter, put_first};
use crate::models::Note;

/// The most notes or deletions in one sync body, so one request can't hold the database long
const MAX_SYNC_ITEMS: usize = 1000;

// MARK: Handlers
pub(crate) fn users_sync(req: &Request, ctx: &Context) -> Result<Response> {
    let user = find_target_user(req, &ctx.auth, policies::can_update)?;
    let body = req.parse_body::<api::SyncBody>()?;
    for (field, len) in [
        ("notes", body.notes.len()),
        ("deletions", body.deletions.len()),
    ] {
        if len > MAX_SYNC_ITEMS {
            return Err(field_error(field, &format!("length_max:{MAX_SYNC_ITEMS}")).into());
        }
    }

    // Taken inside the transaction, so a sync that waited can't store changes with a time that
    // other clients already synced
    let synced_at = ctx.database.transaction(|db| -> Result<Timestamp> {
        let synced_at = Timestamp::now();
        for note in body.notes {
            merge_note(db, user.id, note, synced_at)?;
        }
        for deletion in body.deletions {
            merge_deletion(db, user.id, deletion)?;
        }
        Ok(synced_at)
    })?;

    // Return everything that changed since the last sync, changes within the same second are
    // returned again so none are missed
    let since = body.since.unwrap_or(Timestamp::UNIX_EPOCH);
    let notes = ctx
        .database
        .query::<Note>(
            format!(
                "SELECT {} FROM notes WHERE user_id = ? AND changed_at >= ?",
                Note::columns()
            ),
            (user.id, since),
        )?
        .map(|note| note.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
    let deletions = ctx
        .database
        .query::<(Uuid, Timestamp)>(
            "SELECT id, deleted_at FROM deletions WHERE user_id = ? AND deleted_at >= ?",
            (user.id, since),
        )?
        .map(|deletion| deletion.map(|(id, deleted_at)| api::SyncDeletion { id, deleted_at }))
        .collect::<Result<Vec<_>, _>>()?;
    let order = ctx
        .database
        .query::<Uuid>(
            "SELECT id FROM notes WHERE user_id = ? ORDER BY position ASC, updated_at DESC",
            user.id,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(api::SyncResponse {
        synced_at,
        notes,
        deletions,
        order,
    }))
}

// MARK: Merging
/// Merge a note of the client: a newer change updates it, an unknown note or a note that was
/// deleted before the change is inserted and everything else is skipped
fn merge_note(
    db: &Connection,
    user_id: Uuid,
    note: api::SyncNote,
    synced_at: Timestamp,
) -> Result<()> {
    let body = NoteCreateBody {
        title: note
            .title
            .map(|title| title.trim().to_string())
            .filter(|title| !title.is_empty()),
        body: note.body,
        color: Some(note.color.into()),
        is_pinned: Some(note.is_pinned),
    };
    if body.validate().is_err() {
        return Ok(());
    }

    let existing = db.query_first::<Note>(
        format!("SELECT {} FROM notes WHERE id = ?", Note::columns()),
        note.id,
    )?;
    let prev_filter = match &existing {
        Some(existing) if existing.user_id == user_id && note.updated_at > existing.updated_at => {
            Some(category_filter(existing))
        }
        Some(_) => return Ok(()),
        None => {
            let deleted_at = db.query_first::<Timestamp>(
                "SELECT deleted_at FROM deletions WHERE id = ? AND user_id = ?",
                (note.id, user_id),
            )?;
            if deleted_at.is_some_and(|deleted_at| deleted_at >= note.updated_at) {
                return Ok(());
            }
            db.execute("DELETE FROM deletions WHERE id = ?", note.id)?;
            None
        }
    };

    // Archived notes are never pinned, like with the API
    let mut merged = Note {
        id: note.id,
        user_id,
        is_archived: note.is_archived,
        is_trashed: note.is_trashed,
        created_at: note.created_at,
        updated_at: synced_at,
        ..body.into_note(user_id)
    };
    merged.is_pinned &= !merged.is_archived;
    match prev_filter {
        Some(prev_filter) => {
            db.execute(
                "UPDATE notes SET title = ?, body = ?, color = ?, is_pinned = ?, is_archived = ?, is_trashed = ?, updated_at = ? WHERE id = ?",
                (
                    merged.title.clone(),
                    merged.body.clone(),
                    merged.color,
                    merged.is_pinned,
                    merged.is_archived,
                    merged.is_trashed,
                    merged.updated_at,
                    merged.id,
                ),
            )?;
            if category_filter(&merged) != prev_filter {
                put_first(db, &mut merged)?;
            }
        }
        None => {
            db.insert_note(merged.clone())?;
            put_first(db, &mut merged)?;
        }
    }
    Ok(())
}

/// Delete a note of the user, unless it changed after the deletion
fn merge_deletion(db: &Connection, user_id: Uuid, deletion: api::SyncDeletion) -> Result<()> {
    db.delete_notes(
        "id = ? AND user_id = ? AND updated_at <= ?",
        (deletion.id, user_id, deletion.deleted_at),
    )?;
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde_json::json;
    use small_http::Status;

    use super::*;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, insert_test_note};

    fn sync(
        router: &Router<Context>,
        user_id: Uuid,
        token: &str,
        body: serde_json::Value,
    ) -> api::SyncResponse {
        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{user_id}/sync"))
                .bearer_auth(token)
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        );
        assert_eq!(res.status, Status::Ok);
        serde_json::from_slice(&res.body).unwrap()
    }

    fn time(second: i64) -> String {
        Timestamp::from_second(second).unwrap().to_string()
    }

    fn sync_note(id: Uuid, body: &str, updated_at: i64) -> serde_json::Value {
        json!({
            "id": id, "title": null, "body": body, "color": "default", "isPinned": false,
            "isArchived": false, "isTrashed": false, "createdAt": time(updated_at),
            "updatedAt": time(updated_at)
        })
    }

    fn empty(since: Option<Timestamp>) -> serde_json::Value {
        json!({ "since": since, "notes": [], "deletions": [] })
    }

    #[test]
    fn test_sync_first_returns_everything_and_inserts_first() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let existing = insert_test_note(&ctx, user.id, None, "On the server");

        let id = Uuid::now_v7();
        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [sync_note(id, "From the phone", 100)], "deletions": [] }),
        );
        assert_eq!(res.notes.len(), 2);
        let note = res.notes.iter().find(|note| note.id == id).unwrap();
        assert_eq!(note.body, "From the phone");
        assert_eq!(note.updated_at, res.synced_at);
        assert_eq!(res.order, vec![id, existing.id]);

        // Nothing changed since, only the notes of this second are returned again
        let res = sync(
            &router,
            user.id,
            &token,
            empty(Some(
                Timestamp::from_second(res.synced_at.as_second() + 1).unwrap(),
            )),
        );
        assert!(res.notes.is_empty() && res.deletions.is_empty());
        assert_eq!(res.order.len(), 2);
    }

    #[test]
    fn test_sync_newest_change_wins() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let note = insert_test_note(&ctx, user.id, None, "Server");

        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [sync_note(note.id, "Old", 100)], "deletions": [] }),
        );
        assert_eq!(res.notes[0].body, "Server");

        // Android sends times with fractions of a second
        let newer = Timestamp::now().as_second() + 60;
        let mut archived = sync_note(note.id, "New", newer);
        archived["updatedAt"] = json!(format!("{}.123456Z", time(newer).trim_end_matches('Z')));
        archived["isPinned"] = json!(true);
        archived["isArchived"] = json!(true);
        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [archived], "deletions": [] }),
        );
        assert_eq!(res.notes[0].body, "New");
        assert!(res.notes[0].is_archived && !res.notes[0].is_pinned);
    }

    #[test]
    fn test_sync_deletions() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let deleted = insert_test_note(&ctx, user.id, None, "Deleted");
        let kept = insert_test_note(&ctx, user.id, None, "Kept");

        // A deletion older than the last change doesn't delete the note
        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [], "deletions": [
                { "id": deleted.id, "deletedAt": time(Timestamp::now().as_second() + 60) },
                { "id": kept.id, "deletedAt": time(100) }
            ]}),
        );
        assert_eq!(res.order, vec![kept.id]);
        assert_eq!(res.deletions.len(), 1);
        assert_eq!(res.deletions[0].id, deleted.id);

        // An older change of a deleted note doesn't bring it back
        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [sync_note(deleted.id, "Deleted", 100)], "deletions": [] }),
        );
        assert!(res.notes.iter().all(|note| note.id != deleted.id));

        // Deleting with the API also syncs
        let res = router.handle(
            &Request::delete(format!("http://localhost/api/notes/{}", kept.id)).bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NoContent);
        let res = sync(&router, user.id, &token, empty(None));
        assert!(res.notes.is_empty() && res.order.is_empty());
        assert_eq!(res.deletions.len(), 2);
    }

    #[test]
    fn test_sync_returns_imported_notes_with_older_times() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let res = sync(&router, user.id, &token, empty(None));

        ctx.database
            .insert_note(Note {
                user_id: user.id,
                body: "Imported".to_string(),
                updated_at: Timestamp::from_second(100).unwrap(),
                ..Default::default()
            })
            .unwrap();
        let res = sync(&router, user.id, &token, empty(Some(res.synced_at)));
        assert_eq!(res.notes.len(), 1);
    }

    #[test]
    fn test_sync_skips_invalid_and_foreign_notes() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (other, other_token) = create_test_user_with_session(&ctx);
        let foreign = insert_test_note(&ctx, other.id, None, "Not yours");

        let newer = Timestamp::now().as_second() + 60;
        let res = sync(
            &router,
            user.id,
            &token,
            json!({ "notes": [
                sync_note(Uuid::now_v7(), "", 100),
                sync_note(foreign.id, "Mine now", newer)
            ], "deletions": [{ "id": foreign.id, "deletedAt": time(newer) }] }),
        );
        assert!(res.notes.is_empty() && res.order.is_empty());

        let res = sync(&router, other.id, &other_token, empty(None));
        assert_eq!(res.notes[0].body, "Not yours");

        // Users can only sync their own notes
        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{}/sync", other.id))
                .bearer_auth(&token)
                .header("Content-Type", "application/json")
                .body(empty(None).to_string()),
        );
        assert_eq!(res.status, Status::Forbidden);
    }
}

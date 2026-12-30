/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use small_web_framework::auth::test_utils::{
    create_test_user_with_session, create_test_user_with_session_and_role,
};

use crate::context::{Context, DatabaseHelpers};
use crate::models::Note;

pub(crate) fn insert_test_note(
    ctx: &Context,
    user_id: uuid::Uuid,
    title: Option<&str>,
    body: &str,
) -> Note {
    let note = Note {
        user_id,
        title: title.map(|t| t.to_string()),
        body: body.to_string(),
        ..Default::default()
    };
    ctx.database
        .insert_note(note.clone())
        .expect("Database error");
    note
}

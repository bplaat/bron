/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::Connection;
use jiff::Timestamp;
use small_web_framework::prelude::*;
use uuid::Uuid;

use crate::Context;
pub(crate) use crate::controllers::accounts::{
    accounts_delete, accounts_otp, accounts_show, accounts_update, users_accounts,
    users_accounts_batch, users_accounts_create, users_accounts_reorder,
};
pub(crate) use crate::controllers::exports::{users_exports_2fauth, users_exports_otpauth};
pub(crate) use crate::controllers::groups::{
    groups_delete, groups_show, groups_update, users_groups, users_groups_create,
    users_groups_reorder,
};
pub(crate) use crate::controllers::imports::imports_parse;
pub(crate) use crate::controllers::sync::users_sync;

mod accounts;
mod exports;
mod groups;
mod imports;
mod sync;

// MARK: Handlers
pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "Plaat2FA API v",
        env!("CARGO_PKG_VERSION")
    )))
}

/// Give the rows of a user in `table` the given order: the given ids first, then the other rows
/// in their existing order. Ids of other users are ignored.
pub(crate) fn reorder_rows(
    database: &Connection,
    table: &str,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<()> {
    database.transaction(|db| -> Result<()> {
        let all_ids = db
            .query::<Uuid>(
                format!(
                    "SELECT id FROM {table} WHERE user_id = ? ORDER BY position ASC, created_at ASC"
                ),
                user_id,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        let ordered = ids
            .iter()
            .filter(|id| all_ids.contains(id))
            .chain(all_ids.iter().filter(|id| !ids.contains(id)));
        // Only moved rows are updated, so syncing clients get only those
        let now = Timestamp::now();
        for (position, id) in ordered.enumerate() {
            db.execute(
                format!(
                    "UPDATE {table} SET position = ?, updated_at = ? WHERE id = ? AND position != ?"
                ),
                (position as i64, now, *id, position as i64),
            )?;
        }
        Ok(())
    })
}

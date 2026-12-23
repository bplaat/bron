/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use small_auth::{find_target_user, policies as user_policies};
use small_http::{Request, Response};
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::{Context, DatabaseHelpers, delete_synced};
use crate::controllers::accounts::AccountCreateBody;
use crate::controllers::groups::GroupBody;
use crate::models::{Account, Group};

// MARK: Handlers
pub(crate) fn users_sync(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = match req.parse_body::<api::SyncBody>() {
        Ok(body) => body,
        Err(e) => return Ok(Response::with_status(e)),
    };

    // Merge the changes of the client, groups first because accounts refer to them
    let synced_at = ctx.database.transaction(|db| -> Result<Timestamp> {
        // Taken inside the transaction, so a sync that waited can't store changes with a time that
        // other clients already synced
        let synced_at = Timestamp::now();
        for group in body.groups {
            merge_group(db, user.id, group, synced_at)?;
        }
        for account in body.accounts {
            merge_account(db, user.id, account, synced_at)?;
        }
        for deletion in body.deletions {
            merge_deletion(db, user.id, deletion)?;
        }
        Ok(synced_at)
    })?;

    // Return everything that changed since the last sync, changes within the same second are
    // returned again so none are missed
    let since = body.since.unwrap_or(Timestamp::UNIX_EPOCH);
    let groups = ctx
        .database
        .query::<Group>(
            format!(
                "SELECT {} FROM groups WHERE user_id = ? AND updated_at >= ? ORDER BY position ASC, created_at ASC",
                Group::columns()
            ),
            (user.id, since),
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
    let accounts = ctx
        .database
        .query::<Account>(
            format!(
                "SELECT {} FROM accounts WHERE user_id = ? AND updated_at >= ? ORDER BY position ASC, created_at ASC",
                Account::columns()
            ),
            (user.id, since),
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
    let deletions = ctx
        .database
        .query::<(Uuid, Timestamp)>(
            "SELECT id, deleted_at FROM deletions WHERE user_id = ? AND deleted_at >= ?",
            (user.id, since),
        )?
        .map(|r| r.map(|(id, deleted_at)| api::SyncDeletion { id, deleted_at }))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(api::SyncResponse {
        synced_at,
        groups,
        accounts,
        deletions,
    }))
}

// MARK: Merging
enum Change {
    Skip,
    Update,
    Insert,
}

// Decide what a change of the client does with a group or account of the user: newer changes
// update it, an unknown or older deletion inserts it again and everything else is skipped
fn decide_change(
    db: &Connection,
    table: &str,
    user_id: Uuid,
    id: Uuid,
    changed_at: Timestamp,
) -> Result<Change> {
    if let Some((owner_id, updated_at)) = db
        .query::<(Uuid, Timestamp)>(
            format!("SELECT user_id, updated_at FROM {table} WHERE id = ?"),
            id,
        )?
        .next()
        .transpose()?
    {
        return Ok(if owner_id == user_id && changed_at > updated_at {
            Change::Update
        } else {
            Change::Skip
        });
    }
    let deleted_at = db
        .query::<Timestamp>(
            "SELECT deleted_at FROM deletions WHERE id = ? AND user_id = ?",
            (id, user_id),
        )?
        .next()
        .transpose()?;
    match deleted_at {
        Some(deleted_at) if deleted_at >= changed_at => Ok(Change::Skip),
        Some(_) => {
            db.execute("DELETE FROM deletions WHERE id = ?", id)?;
            Ok(Change::Insert)
        }
        None => Ok(Change::Insert),
    }
}

fn merge_group(
    db: &Connection,
    user_id: Uuid,
    group: api::SyncGroup,
    synced_at: Timestamp,
) -> Result<()> {
    let body = GroupBody {
        name: group.name.trim().to_string(),
    };
    if body.validate().is_err() {
        return Ok(());
    }
    match decide_change(db, "groups", user_id, group.id, group.updated_at)? {
        Change::Skip => {}
        Change::Update => {
            db.execute(
                "UPDATE groups SET name = ?, position = ?, updated_at = ? WHERE id = ?",
                (body.name, group.position, synced_at, group.id),
            )?;
        }
        Change::Insert => db.insert_group(Group {
            id: group.id,
            user_id,
            name: body.name,
            position: group.position,
            created_at: group.created_at,
            updated_at: synced_at,
        })?,
    }
    Ok(())
}

fn merge_account(
    db: &Connection,
    user_id: Uuid,
    account: api::SyncAccount,
    synced_at: Timestamp,
) -> Result<()> {
    // Accounts of deleted or unknown groups are moved to no group
    let group_id = match account.group_id {
        Some(group_id) => db
            .query::<Uuid>(
                "SELECT id FROM groups WHERE id = ? AND user_id = ?",
                (group_id, user_id),
            )?
            .next()
            .transpose()?,
        None => None,
    };
    let body = AccountCreateBody::from(api::AccountCreateBody {
        group_id,
        otp_type: account.otp_type,
        service: account.service.trim().to_string(),
        account: Some(account.account),
        secret: account.secret,
        algorithm: Some(account.algorithm),
        digits: Some(account.digits),
        period: Some(account.period),
        counter: Some(account.counter),
        icon: account.icon,
    });
    if body.validate().is_err() {
        return Ok(());
    }
    if let Change::Skip = decide_change(db, "accounts", user_id, account.id, account.updated_at)? {
        return Ok(());
    }

    // Nothing refers to accounts, so an update can replace the row
    let mut merged = Account {
        id: account.id,
        user_id,
        position: account.position,
        created_at: account.created_at,
        updated_at: synced_at,
        ..Default::default()
    };
    body.apply(&mut merged);
    db.execute(
        format!(
            "INSERT OR REPLACE INTO accounts ({}) VALUES ({})",
            Account::columns(),
            Account::values()
        ),
        merged,
    )?;
    Ok(())
}

fn merge_deletion(db: &Connection, user_id: Uuid, deletion: api::SyncDeletion) -> Result<()> {
    for table in ["groups", "accounts"] {
        let updated_at = db
            .query::<Timestamp>(
                format!("SELECT updated_at FROM {table} WHERE id = ? AND user_id = ?"),
                (deletion.id, user_id),
            )?
            .next()
            .transpose()?;
        match updated_at {
            // A change after the deletion wins
            Some(updated_at) if updated_at > deletion.deleted_at => return Ok(()),
            Some(_) => return delete_synced(db, table, user_id, deletion.id),
            None => {}
        }
    }
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod test {
    use small_http::Status;

    use super::*;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, insert_test_account};

    const SECRET: &str = "JBSWY3DPEHPK3PXP";

    fn sync(
        router: &small_router::Router<Context>,
        user_id: Uuid,
        token: &str,
        body: serde_json::Value,
    ) -> api::SyncResponse {
        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{user_id}/sync"))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        );
        assert_eq!(res.status, Status::Ok);
        serde_json::from_slice(&res.body).unwrap()
    }

    fn time(second: i64) -> String {
        Timestamp::from_second(second).unwrap().to_string()
    }

    fn sync_account(id: Uuid, service: &str, updated_at: i64) -> serde_json::Value {
        serde_json::json!({
            "id": id, "otpType": "totp", "service": service, "account": "", "secret": SECRET,
            "algorithm": "sha1", "digits": 6, "period": 30, "counter": 0, "position": 0,
            "createdAt": time(updated_at), "updatedAt": time(updated_at)
        })
    }

    #[test]
    fn test_sync_first_returns_everything_and_inserts() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "GitHub");

        let group_id = Uuid::now_v7();
        let account_id = Uuid::now_v7();
        let mut account = sync_account(account_id, "GitLab", 100);
        account["groupId"] = serde_json::json!(group_id);
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({
                "groups": [{"id": group_id, "name": "Work", "position": 0, "createdAt": time(100), "updatedAt": time(100)}],
                "accounts": [account],
                "deletions": []
            }),
        );
        assert_eq!(res.groups.len(), 1);
        assert_eq!(res.accounts.len(), 2);
        let gitlab = res.accounts.iter().find(|a| a.id == account_id).unwrap();
        assert_eq!(gitlab.group_id, Some(group_id));
        assert_eq!(gitlab.user_id, user.id);
        assert_eq!(gitlab.updated_at, res.synced_at);

        // Nothing changed since, only the records of this second are returned again
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"since": time(res.synced_at.as_second() + 1), "groups": [], "accounts": [], "deletions": []}),
        );
        assert!(res.groups.is_empty() && res.accounts.is_empty() && res.deletions.is_empty());
    }

    #[test]
    fn test_sync_newest_change_wins() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let account = insert_test_account(&ctx, user.id, "GitHub");

        // An older change of the client loses
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [sync_account(account.id, "Old", 100)], "deletions": []}),
        );
        assert_eq!(res.accounts[0].service, "GitHub");

        // A newer change wins
        let newer = Timestamp::now().as_second() + 60;
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [sync_account(account.id, "New", newer)], "deletions": []}),
        );
        assert_eq!(res.accounts[0].service, "New");
    }

    #[test]
    fn test_sync_deletions() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let deleted = insert_test_account(&ctx, user.id, "Deleted");
        let kept = insert_test_account(&ctx, user.id, "Kept");

        // A deletion of the client removes the account, an older deletion than the last change not
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [], "deletions": [
                {"id": deleted.id, "deletedAt": time(Timestamp::now().as_second() + 60)},
                {"id": kept.id, "deletedAt": time(100)}
            ]}),
        );
        assert_eq!(res.accounts.len(), 1);
        assert_eq!(res.accounts[0].id, kept.id);
        assert_eq!(res.deletions.len(), 1);
        assert_eq!(res.deletions[0].id, deleted.id);

        // An older change of a deleted account doesn't bring it back
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [sync_account(deleted.id, "Deleted", 100)], "deletions": []}),
        );
        assert!(res.accounts.iter().all(|a| a.id != deleted.id));

        // Deleting with the API also syncs
        let res = router.handle(
            &Request::delete(format!("http://localhost/api/accounts/{}", kept.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NoContent);
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [], "deletions": []}),
        );
        assert!(res.accounts.is_empty());
        assert_eq!(res.deletions.len(), 2);
    }

    #[test]
    fn test_sync_skips_invalid_and_foreign_records() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let mut invalid = sync_account(Uuid::now_v7(), "Invalid", 100);
        invalid["secret"] = serde_json::json!("!!!");
        let mut unknown_group = sync_account(Uuid::now_v7(), "No group", 100);
        unknown_group["groupId"] = serde_json::json!(Uuid::now_v7());
        let res = sync(
            &router,
            user.id,
            &token,
            serde_json::json!({"groups": [], "accounts": [invalid, unknown_group], "deletions": []}),
        );
        assert_eq!(res.accounts.len(), 1);
        assert_eq!(res.accounts[0].group_id, None);

        // Accounts of other users can't be changed
        let (other_user, other_token) = create_test_user_with_session(&ctx);
        let account = insert_test_account(&ctx, user.id, "GitHub");
        let newer = Timestamp::now().as_second() + 60;
        let res = sync(
            &router,
            other_user.id,
            &other_token,
            serde_json::json!({"groups": [], "accounts": [sync_account(account.id, "Stolen", newer)], "deletions": [{"id": account.id, "deletedAt": time(newer)}]}),
        );
        assert!(res.accounts.is_empty());
        let service = ctx
            .database
            .query_some::<String>("SELECT service FROM accounts WHERE id = ?", account.id)
            .unwrap();
        assert_eq!(service, "GitHub");
    }
}

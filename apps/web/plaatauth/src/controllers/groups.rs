/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::Connection;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::Context;
use crate::controllers::{all_exist, parse_body_ctx, parse_path_id};
use crate::models::Group;
use crate::models::group::validators;

#[derive(Validate, FromStruct)]
#[validate(context(Context))]
#[from_struct(api::GroupBody, only_from)]
struct GroupBody {
    #[validate(length(min = 1, max = 64), custom(validators::is_unique_name))]
    name: String,
    user_ids: Vec<Uuid>,
}

fn group_to_api(db: &Connection, group: Group) -> Result<api::Group> {
    Ok(api::Group {
        user_ids: db
            .query::<Uuid>(
                "SELECT user_id FROM group_users WHERE group_id = ?",
                group.id,
            )?
            .collect::<Result<Vec<_>, _>>()?,
        id: group.id,
        name: group.name,
        created_at: group.created_at,
        updated_at: group.updated_at,
    })
}

fn get_group(ctx: &Context, group_id: Uuid) -> Result<Option<Group>> {
    Ok(ctx
        .database
        .query::<Group>(
            format!(
                "SELECT {} FROM groups WHERE id = ? LIMIT 1",
                Group::columns()
            ),
            group_id,
        )?
        .next()
        .transpose()?)
}

/// Store a group and replace its members in one transaction
fn save_group(db: &Connection, group: &Group, user_ids: &[Uuid], insert: bool) -> Result<()> {
    db.transaction(|db| -> Result<()> {
        if insert {
            db.execute(
                format!(
                    "INSERT INTO groups ({}) VALUES ({})",
                    Group::columns(),
                    Group::values()
                ),
                group.clone(),
            )?;
        } else {
            db.execute(
                "UPDATE groups SET name = ?, updated_at = ? WHERE id = ?",
                (group.name.clone(), group.updated_at, group.id),
            )?;
        }
        db.execute("DELETE FROM group_users WHERE group_id = ?", group.id)?;
        for user_id in user_ids {
            db.execute(
                "INSERT OR IGNORE INTO group_users (group_id, user_id) VALUES (?, ?)",
                (group.id, *user_id),
            )?;
        }
        Ok(())
    })
}

pub(crate) fn admin_groups_index(_: &Request, ctx: &Context) -> Result<Response> {
    let groups = ctx
        .database
        .query::<Group>(
            format!("SELECT {} FROM groups ORDER BY name ASC", Group::columns()),
            (),
        )?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|group| group_to_api(&ctx.database, group))
        .collect::<Result<Vec<_>>>()?;
    Ok(Response::with_json(groups))
}

pub(crate) fn admin_groups_create(req: &Request, ctx: &Context) -> Result<Response> {
    let body = parse_body_ctx!(req, api::GroupBody, GroupBody, ctx);
    if !all_exist(&ctx.database, "users", &body.user_ids)? {
        return Ok(Response::with_status(Status::NotFound));
    }
    let group = Group {
        name: body.name,
        ..Default::default()
    };
    save_group(&ctx.database, &group, &body.user_ids, true)?;
    Ok(Response::with_json(group_to_api(&ctx.database, group)?))
}

pub(crate) fn admin_groups_update(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(group) = parse_path_id(req, "group_id")
        .map(|id| get_group(ctx, id))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let mut validate_ctx = ctx.clone();
    validate_ctx.update_target_id = Some(group.id);
    let body = parse_body_ctx!(req, api::GroupBody, GroupBody, &validate_ctx);
    if !all_exist(&ctx.database, "users", &body.user_ids)? {
        return Ok(Response::with_status(Status::NotFound));
    }
    let group = Group {
        name: body.name,
        updated_at: Timestamp::now(),
        ..group
    };
    save_group(&ctx.database, &group, &body.user_ids, false)?;
    Ok(Response::with_json(group_to_api(&ctx.database, group)?))
}

pub(crate) fn admin_groups_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(group_id) = parse_path_id(req, "group_id") else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let result = ctx
        .database
        .execute("DELETE FROM groups WHERE id = ?", group_id)?;
    if result.affected_rows == 0 {
        return Ok(Response::with_status(Status::NotFound));
    }
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::*;

    #[test]
    fn test_group_crud_and_unknown_member() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (admin, token) = create_test_admin_with_session(&ctx);

        let res = router.handle(&api_request(
            "POST",
            "/api/admin/groups",
            &token,
            serde_json::json!({ "name": "admins", "userIds": [admin.id] }),
        ));
        assert_eq!(res.status, Status::Ok);
        let group = serde_json::from_slice::<api::Group>(&res.body).unwrap();
        assert_eq!(group.user_ids, vec![admin.id]);

        let res = router.handle(&api_request(
            "POST",
            "/api/admin/groups",
            &token,
            serde_json::json!({ "name": "ADMINS", "userIds": [] }),
        ));
        assert_eq!(res.status, Status::BadRequest);

        let res = router.handle(&api_request(
            "PUT",
            &format!("/api/admin/groups/{}", group.id),
            &token,
            serde_json::json!({ "name": "admins", "userIds": [Uuid::now_v7()] }),
        ));
        assert_eq!(res.status, Status::NotFound);

        let res = router.handle(&api_request(
            "PUT",
            &format!("/api/admin/groups/{}", group.id),
            &token,
            serde_json::json!({ "name": "admins", "userIds": [] }),
        ));
        assert_eq!(res.status, Status::Ok);
        assert!(
            serde_json::from_slice::<api::Group>(&res.body)
                .unwrap()
                .user_ids
                .is_empty()
        );

        let res = router.handle(&api_request(
            "DELETE",
            &format!("/api/admin/groups/{}", group.id),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::NoContent);
    }
}

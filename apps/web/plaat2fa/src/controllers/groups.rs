/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::execute_args;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use validate::Validate;

use crate::api;
use crate::context::{Context, DatabaseHelpers, delete_synced, next_position};
use crate::controllers::users::find_target_user;
use crate::controllers::{parse_body, parse_path_id, reorder_rows};
use crate::models::Group;
use crate::models::group::policies;
use crate::models::user::policies as user_policies;

// MARK: Bodies
#[derive(Validate, FromStruct)]
#[from_struct(api::GroupBody, only_from)]
pub(crate) struct GroupBody {
    #[validate(length(min = 1, max = 64))]
    pub(crate) name: String,
}

// MARK: User handlers
pub(crate) fn users_groups(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, ctx, user_policies::can_show)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let groups = ctx
        .database
        .query::<Group>(
            format!(
                "SELECT {} FROM groups WHERE user_id = ? ORDER BY position ASC, created_at ASC",
                Group::columns()
            ),
            user.id,
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(api::GroupIndexResponse {
        data: groups,
    }))
}

pub(crate) fn users_groups_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, ctx, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::GroupBody, GroupBody);

    // Place the new group last
    let group = ctx.database.transaction(|db| -> Result<Group> {
        let group = Group {
            user_id: user.id,
            name: body.name.trim().to_string(),
            position: next_position(db, "groups", user.id)?,
            ..Default::default()
        };
        db.insert_group(group.clone())?;
        Ok(group)
    })?;
    Ok(Response::with_status(Status::Created).json(api::Group::from(group)))
}

pub(crate) fn users_groups_reorder(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, ctx, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = match req.parse_body::<api::ReorderBody>() {
        Ok(body) => body,
        Err(e) => return Ok(Response::with_status(e)),
    };
    reorder_rows(&ctx.database, "groups", user.id, &body.ids)?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Group handlers
pub(crate) fn groups_show(req: &Request, ctx: &Context) -> Result<Response> {
    let group = match find_group(req, ctx)? {
        Ok(group) => group,
        Err(res) => return Ok(res),
    };
    Ok(Response::with_json(api::Group::from(group)))
}

pub(crate) fn groups_update(req: &Request, ctx: &Context) -> Result<Response> {
    let mut group = match find_group(req, ctx)? {
        Ok(group) => group,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::GroupBody, GroupBody);
    group.name = body.name.trim().to_string();
    group.updated_at = Timestamp::now();
    execute_args!(
        ctx.database,
        "UPDATE groups SET name = :name, updated_at = :updated_at WHERE id = :id",
        Args {
            name: group.name.clone(),
            updated_at: group.updated_at,
            id: group.id
        }
    )?;
    Ok(Response::with_json(api::Group::from(group)))
}

pub(crate) fn groups_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let group = match find_group(req, ctx)? {
        Ok(group) => group,
        Err(res) => return Ok(res),
    };
    // The foreign key moves the accounts of the group to no group
    ctx.database
        .transaction(|db| delete_synced(db, "groups", group.user_id, group.id))?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Utils
fn find_group(req: &Request, ctx: &Context) -> Result<Result<Group, Response>> {
    let Some(auth_user) = ctx.auth_user.as_ref() else {
        return Ok(Err(Response::with_status(Status::Unauthorized)));
    };
    let Some(group_id) = parse_path_id(req, "group_id") else {
        return Ok(Err(Response::with_status(Status::BadRequest)));
    };
    let Some(group) = ctx
        .database
        .query::<Group>(
            format!(
                "SELECT {} FROM groups WHERE id = ? LIMIT 1",
                Group::columns()
            ),
            group_id,
        )?
        .next()
        .transpose()?
    else {
        return Ok(Err(Response::with_status(Status::NotFound)));
    };
    if !policies::can_access(auth_user, &group) {
        return Ok(Err(Response::with_status(Status::NotFound)));
    }
    Ok(Ok(group))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use uuid::Uuid;

    use super::*;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, insert_test_account};

    fn send(
        router: &small_router::Router<Context>,
        req: Request,
        token: &str,
        body: Option<String>,
    ) -> Response {
        let req = req.header("Authorization", format!("Bearer {token}"));
        router.handle(&match body {
            Some(body) => req.header("Content-Type", "application/json").body(body),
            None => req,
        })
    }

    fn list(router: &small_router::Router<Context>, user_id: Uuid, token: &str) -> Vec<api::Group> {
        let res = send(
            router,
            Request::get(format!("http://localhost/api/users/{user_id}/groups")),
            token,
            None,
        );
        assert_eq!(res.status, Status::Ok);
        serde_json::from_slice::<api::GroupIndexResponse>(&res.body)
            .unwrap()
            .data
    }

    fn create(
        router: &small_router::Router<Context>,
        user_id: Uuid,
        token: &str,
        name: &str,
    ) -> api::Group {
        let res = send(
            router,
            Request::post(format!("http://localhost/api/users/{user_id}/groups")),
            token,
            Some(format!(r#"{{"name":"{name}"}}"#)),
        );
        assert_eq!(res.status, Status::Created);
        serde_json::from_slice::<api::Group>(&res.body).unwrap()
    }

    #[test]
    fn test_users_groups_create_and_index() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        create(&router, user.id, &token, "Work");
        create(&router, user.id, &token, " Personal ");
        let names = list(&router, user.id, &token)
            .into_iter()
            .map(|g| g.name)
            .collect::<Vec<_>>();
        assert_eq!(names, ["Work", "Personal"]);
    }

    #[test]
    fn test_users_groups_create_validation() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let res = send(
            &router,
            Request::post(format!("http://localhost/api/users/{}/groups", user.id)),
            &token,
            Some(r#"{"name":""}"#.to_string()),
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_users_groups_reorder() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let a = create(&router, user.id, &token, "A");
        let b = create(&router, user.id, &token, "B");
        let res = send(
            &router,
            Request::put(format!(
                "http://localhost/api/users/{}/groups/reorder",
                user.id
            )),
            &token,
            Some(format!(r#"{{"ids":["{}"]}}"#, b.id)),
        );
        assert_eq!(res.status, Status::NoContent);
        let ids = list(&router, user.id, &token)
            .into_iter()
            .map(|g| g.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, [b.id, a.id]);
    }

    #[test]
    fn test_groups_update_and_delete_keeps_accounts() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let group = create(&router, user.id, &token, "Work");
        let account = insert_test_account(&ctx, user.id, "GitHub");
        ctx.database
            .execute(
                "UPDATE accounts SET group_id = ? WHERE id = ?",
                (group.id, account.id),
            )
            .unwrap();
        let url = format!("http://localhost/api/groups/{}", group.id);

        let res = send(
            &router,
            Request::put(url.clone()),
            &token,
            Some(r#"{"name":"Job"}"#.to_string()),
        );
        assert_eq!(res.status, Status::Ok);
        assert_eq!(
            serde_json::from_slice::<api::Group>(&res.body)
                .unwrap()
                .name,
            "Job"
        );

        let res = send(&router, Request::delete(url.clone()), &token, None);
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(
            send(&router, Request::get(url), &token, None).status,
            Status::NotFound
        );
        let group_id = ctx
            .database
            .query_some::<Option<Uuid>>("SELECT group_id FROM accounts WHERE id = ?", account.id)
            .unwrap();
        assert!(group_id.is_none());
    }

    #[test]
    fn test_groups_show_other_user_not_found() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (_, other_token) = create_test_user_with_session(&ctx);
        let group = create(&router, user.id, &token, "Work");
        let res = send(
            &router,
            Request::get(format!("http://localhost/api/groups/{}", group.id)),
            &other_token,
            None,
        );
        assert_eq!(res.status, Status::NotFound);
    }
}

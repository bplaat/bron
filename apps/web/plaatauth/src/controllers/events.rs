/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use serde::Deserialize;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::Context;
use crate::models::Event;

#[derive(Deserialize, Validate)]
#[serde(default)]
struct IndexQuery {
    #[validate(range(min = 1))]
    page: i64,
    #[validate(range(min = 1, max = 100))]
    limit: i64,
}

impl Default for IndexQuery {
    fn default() -> Self {
        Self { page: 1, limit: 50 }
    }
}

pub(crate) fn admin_events_index(req: &Request, ctx: &Context) -> Result<Response> {
    let query = match req
        .url
        .query()
        .map(serde_urlencoded::from_str::<IndexQuery>)
    {
        None => IndexQuery::default(),
        Some(Ok(query)) => query,
        Some(Err(_)) => return Ok(Response::with_status(Status::BadRequest)),
    };
    if let Err(report) = query.validate() {
        return Ok(crate::controllers::bad_request(report));
    }

    let db = &ctx.database;
    let total = db.query_some::<i64>("SELECT COUNT(id) FROM events", ())?;
    let events = db
        .query::<Event>(
            format!(
                "SELECT {} FROM events ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
                Event::columns()
            ),
            (query.limit, (query.page - 1) * query.limit),
        )?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|event| -> Result<api::Event> {
            let name = |sql: &str, id: Option<Uuid>| -> Result<Option<String>> {
                match id {
                    Some(id) => Ok(db.query::<String>(sql, id)?.next().transpose()?),
                    None => Ok(None),
                }
            };
            Ok(api::Event {
                username: name("SELECT username FROM users WHERE id = ?", event.user_id)?,
                app_name: name("SELECT name FROM apps WHERE id = ?", event.app_id)?,
                id: event.id,
                kind: event.kind.into(),
                user_id: event.user_id,
                app_id: event.app_id,
                ip_address: event.ip_address,
                detail: event.detail,
                created_at: event.created_at,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Response::with_json(api::EventIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: events,
    }))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::models::EventKind;
    use crate::models::event::log_event;
    use crate::router;
    use crate::test_utils::*;

    #[test]
    fn test_events_index() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (admin, token) = create_test_admin_with_session(&ctx);
        log_event(
            &ctx.database,
            EventKind::Login,
            Some(admin.id),
            None,
            "127.0.0.1",
            None,
        )
        .unwrap();

        let res = router.handle(
            &Request::get("http://localhost/api/admin/events?limit=10")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::Ok);
        let events = serde_json::from_slice::<api::EventIndexResponse>(&res.body).unwrap();
        assert_eq!(events.pagination.total, 1);
        assert_eq!(
            events.data[0].username.as_deref(),
            Some(admin.username.as_str())
        );

        let res = router.handle(
            &Request::get("http://localhost/api/admin/events?limit=1000")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::BadRequest);
    }
}

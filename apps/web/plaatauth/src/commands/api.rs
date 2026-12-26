/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use anyhow::{Result, bail};
use jiff::Timestamp;
use small_web_framework::auth::{hash_token, random_token};
use small_web_framework::commands::{self, Command};
use small_web_framework::prelude::*;

use crate::context::{Context, DatabaseHelpers};
use crate::cookies::session_cookie_name;
use crate::layers::CSRF_HEADER;
use crate::models::{Session, User, UserRole};

pub(crate) fn command() -> Command {
    commands::api(|req, email| send_as_admin(&Context::from_env()?, req, email))
}

/// Send the request with a session of an active admin, that is removed afterwards
fn send_as_admin(ctx: &Context, req: Request, email: Option<&str>) -> Result<Response> {
    let admin = ctx.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE role = ? AND active = 1 AND (?2 IS NULL OR email = ?2)
            ORDER BY created_at LIMIT 1",
            User::columns()
        ),
        (UserRole::Admin, email.map(str::to_string)),
    )?;
    let Some(admin) = admin else {
        match email {
            Some(email) => bail!("There is no active admin with the email {email}"),
            None => bail!("There is no active admin yet"),
        }
    };
    let token = random_token();
    let session = Session {
        user_id: admin.id,
        token_hash: hash_token(&token),
        ip_address: "127.0.0.1".to_string(),
        client_name: Some("api command".to_string()),
        expires_at: Timestamp::now() + Duration::from_secs(60),
        ..Default::default()
    };
    ctx.database.insert_session(&session)?;
    let req = req
        .header(
            "Cookie",
            format!("{}={token}", session_cookie_name(ctx.is_secure())),
        )
        .header(CSRF_HEADER.0, CSRF_HEADER.1);
    let res = crate::router(ctx.clone()).handle(&req);
    ctx.database
        .execute("DELETE FROM sessions WHERE id = ?", session.id)?;
    Ok(res)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::create_test_admin_with_session;

    fn count(ctx: &Context, query: &str) -> i64 {
        ctx.database.query_some::<i64>(query, ()).unwrap()
    }

    #[test]
    fn test_api_creates_app_and_removes_session() {
        let ctx = Context::with_memory_database("http://localhost".to_string()).unwrap();
        create_test_admin_with_session(&ctx);
        let body = r#"{"slug":"music","name":"Music","kind":"oidc","publicClient":false,
            "redirectUris":["https://music.example.com/auth/callback"],"subjectMode":"user_id",
            "groupIds":[],"userIds":[]}"#;
        let req = Request::post("http://localhost/api/admin/apps")
            .header("Content-Type", "application/json")
            .body(body);
        let res = send_as_admin(&ctx, req, None).unwrap();
        assert_eq!(res.status, Status::Ok);
        assert_eq!(
            count(&ctx, "SELECT COUNT(id) FROM apps WHERE slug = 'music'"),
            1
        );
        assert_eq!(count(&ctx, "SELECT COUNT(id) FROM sessions"), 1);
    }

    #[test]
    fn test_api_needs_active_admin() {
        let ctx = Context::with_memory_database("http://localhost".to_string()).unwrap();
        let req = || Request::get("http://localhost/api/admin/apps");
        assert!(send_as_admin(&ctx, req(), None).is_err());
        let (admin, _) = create_test_admin_with_session(&ctx);
        let res = send_as_admin(&ctx, req(), Some(&admin.email)).unwrap();
        assert_eq!(res.status, Status::Ok);
        assert!(send_as_admin(&ctx, req(), Some("nobody@example.com")).is_err());
    }
}

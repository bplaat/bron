/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The `api` subcommand, that sends requests to the API as an admin

use std::time::Duration;

use anyhow::{Result, bail};
use jiff::Timestamp;
use small_auth::cli::{ApiArgs, print_response};
use small_auth::{hash_token, random_token};

use crate::context::{Context, DatabaseHelpers};
use crate::cookies::session_cookie_name;
use crate::layers::CSRF_HEADER;
use crate::models::{Session, User, UserRole};

/// Send the request with a session of an active admin, that is removed afterwards
pub(crate) fn run_api(args: &ApiArgs, ctx: &Context) -> Result<bool> {
    let admin = ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE role = ? AND active = 1 AND (?2 IS NULL OR email = ?2)
                ORDER BY created_at LIMIT 1",
                User::columns()
            ),
            (UserRole::Admin, args.as_email.clone()),
        )?
        .next()
        .transpose()?;
    let Some(admin) = admin else {
        match &args.as_email {
            Some(email) => bail!("There is no active admin with the email {email}"),
            None => bail!("There is no active admin yet"),
        }
    };
    let req = args.request()?;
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
    Ok(print_response(&res))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::create_test_admin_with_session;

    fn api(ctx: &Context, args: &[&str]) -> Result<bool> {
        run_api(
            &ApiArgs::parse(args.iter().map(|arg| (*arg).to_string()))?,
            ctx,
        )
    }

    fn count(ctx: &Context, query: &str) -> i64 {
        ctx.database.query_some::<i64>(query, ()).unwrap()
    }

    #[test]
    fn creates_an_app_as_admin_and_removes_its_session() {
        let ctx = Context::with_memory_database("http://localhost".to_string()).unwrap();
        create_test_admin_with_session(&ctx);
        let body = r#"{"slug":"music","name":"Music","kind":"oidc","publicClient":false,
            "redirectUris":["https://music.example.com/auth/callback"],"subjectMode":"user_id",
            "groupIds":[],"userIds":[]}"#;
        assert!(api(&ctx, &["POST", "/api/admin/apps", body]).unwrap());
        assert_eq!(
            count(&ctx, "SELECT COUNT(id) FROM apps WHERE slug = 'music'"),
            1
        );
        assert_eq!(count(&ctx, "SELECT COUNT(id) FROM sessions"), 1);
        assert!(!api(&ctx, &["DELETE", "/api/admin/apps/nope"]).unwrap());
    }

    #[test]
    fn needs_an_active_admin() {
        let ctx = Context::with_memory_database("http://localhost".to_string()).unwrap();
        assert!(api(&ctx, &["GET", "/api/admin/apps"]).is_err());
        let (admin, _) = create_test_admin_with_session(&ctx);
        assert!(api(&ctx, &["GET", "/api/admin/apps", "--as", &admin.email]).unwrap());
        assert!(
            api(
                &ctx,
                &["GET", "/api/admin/apps", "--as", "nobody@example.com"]
            )
            .is_err()
        );
    }
}

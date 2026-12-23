/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;

use anyhow::Result;
use small_http::{Request, Response, Status};

use crate::context::Context;
use crate::controllers::require_auth;
use crate::{api, imports};

// MARK: Handlers
pub(crate) fn imports_parse(req: &Request, ctx: &Context) -> Result<Response> {
    let user = require_auth!(ctx);
    let body = match req.parse_body::<api::ImportParseBody>() {
        Ok(body) => body,
        Err(e) => return Ok(Response::with_status(e)),
    };

    let (format, accounts) = match imports::parse(&body.content) {
        Ok(result) => result,
        Err(_) => {
            let mut report = validate::Report::new();
            report.insert_error("content", "backup_invalid");
            return Ok(Response::with_status(Status::BadRequest).json(api::Report::from(report)));
        }
    };

    // Accounts with the same secret as an existing account are duplicates
    let existing_secrets = ctx
        .database
        .query::<String>("SELECT secret FROM accounts WHERE user_id = ?", user.id)?
        .collect::<Result<HashSet<_>, _>>()?;
    let accounts = accounts
        .into_iter()
        .map(|account| api::ImportedAccount {
            is_duplicate: existing_secrets.contains(&account.secret),
            otp_type: account.otp_type.into(),
            service: account.service,
            account: account.account,
            secret: account.secret,
            algorithm: account.algorithm.into(),
            digits: account.digits,
            period: account.period,
            counter: account.counter,
            icon: account.icon,
        })
        .collect();
    Ok(Response::with_json(api::ImportParseResponse {
        format,
        accounts,
    }))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::{create_test_user_with_session, insert_test_account};

    fn post_parse(router: &small_router::Router<Context>, token: &str, content: &str) -> Response {
        router.handle(
            &Request::post("http://localhost/api/imports/parse")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(serde_json::json!({ "content": content }).to_string()),
        )
    }

    #[test]
    fn test_imports_parse_marks_duplicates() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "GitHub");

        let res = post_parse(
            &router,
            &token,
            "otpauth://totp/GitHub:me?secret=JBSWY3DPEHPK3PXP\notpauth://totp/GitLab:me?secret=GEZDGNBVGY3TQOJQ",
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::ImportParseResponse>(&res.body).unwrap();
        assert!(response.format == api::ImportFormat::Otpauth);
        assert_eq!(response.accounts.len(), 2);
        assert!(response.accounts[0].is_duplicate);
        assert!(!response.accounts[1].is_duplicate);
        // Parsing creates nothing
        assert_eq!(
            ctx.database
                .query_some::<i64>("SELECT COUNT(*) FROM accounts", ())
                .unwrap(),
            1
        );
    }

    #[test]
    fn test_imports_parse_invalid() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let res = post_parse(&router, &token, "not a backup");
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        assert_eq!(report.0["content"], ["backup_invalid"]);
    }

    #[test]
    fn test_imports_parse_unauthorized() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let res = router.handle(
            &Request::post("http://localhost/api/imports/parse")
                .header("Content-Type", "application/json")
                .body(r#"{"content":""}"#),
        );
        assert_eq!(res.status, Status::Unauthorized);
    }
}

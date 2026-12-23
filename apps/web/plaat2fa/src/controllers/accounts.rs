/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::execute_args;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_auth::{find_target_user, policies as user_policies};
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::{Context, DatabaseHelpers, delete_synced, next_position};
use crate::controllers::{parse_body, parse_path_id, reorder_rows};
use crate::models::account::policies;
use crate::models::account::validators::{is_base32, is_icon_data_url};
use crate::models::{Account, OtpAlgorithm, OtpType};

// MARK: Bodies
#[derive(Validate, FromStruct)]
#[from_struct(api::AccountCreateBody, only_from)]
pub(crate) struct AccountCreateBody {
    group_id: Option<Uuid>,
    otp_type: OtpType,
    #[validate(length(min = 1, max = 128))]
    service: String,
    #[validate(length(max = 256))]
    account: Option<String>,
    #[validate(custom(is_base32))]
    secret: String,
    algorithm: Option<OtpAlgorithm>,
    #[validate(range(min = 5, max = 10))]
    digits: Option<i64>,
    #[validate(range(min = 1, max = 3600))]
    period: Option<i64>,
    #[validate(range(min = 0))]
    counter: Option<i64>,
    #[validate(custom(is_icon_data_url))]
    icon: Option<String>,
}

impl AccountCreateBody {
    // Apply the body to an account, Steam codes always have five digits
    pub(crate) fn apply(self, account: &mut Account) {
        let defaults = Account::default();
        account.group_id = self.group_id;
        account.otp_type = self.otp_type;
        account.service = self.service;
        account.account = self.account.unwrap_or_default();
        account.secret = otp::normalize_secret(&self.secret);
        account.algorithm = self.algorithm.unwrap_or(defaults.algorithm);
        account.digits = if self.otp_type == OtpType::Steam {
            otp::STEAM_DIGITS
        } else {
            self.digits.unwrap_or(defaults.digits)
        };
        account.period = self.period.unwrap_or(defaults.period);
        account.counter = self.counter.unwrap_or(defaults.counter);
        account.icon = self.icon;
    }
}

// MARK: User handlers
pub(crate) fn users_accounts(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_show)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let accounts = ctx
        .database
        .query::<Account>(
            format!(
                "SELECT {} FROM accounts WHERE user_id = ? ORDER BY position ASC, created_at ASC",
                Account::columns()
            ),
            user.id,
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(api::AccountIndexResponse {
        data: accounts,
    }))
}

pub(crate) fn users_accounts_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::AccountCreateBody, AccountCreateBody);
    if let Some(res) = check_group(ctx, user.id, body.group_id)? {
        return Ok(res);
    }

    // Place the new account last, so the positions of the other accounts don't change for syncing clients
    let mut account = Account {
        user_id: user.id,
        ..Default::default()
    };
    body.apply(&mut account);
    let account = ctx.database.transaction(|db| -> Result<Account> {
        let account = Account {
            position: next_position(db, "accounts", user.id)?,
            ..account.clone()
        };
        db.insert_account(account.clone())?;
        Ok(account)
    })?;
    Ok(Response::with_status(Status::Created).json(api::Account::from(account)))
}

pub(crate) fn users_accounts_batch(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = match req.parse_body::<api::AccountBatchCreateBody>() {
        Ok(body) => body,
        Err(e) => return Ok(Response::with_status(e)),
    };

    // Validate all accounts first, the report keys are prefixed with the index of the account
    let mut report = validate::Report::new();
    let mut bodies = Vec::with_capacity(body.accounts.len());
    for (index, account) in body.accounts.into_iter().enumerate() {
        let account = AccountCreateBody::from(account);
        if let Err(account_report) = account.validate() {
            for (field, errors) in account_report.0 {
                for error in errors {
                    report.insert_error(format!("accounts.{index}.{field}"), error);
                }
            }
        }
        if check_group(ctx, user.id, account.group_id)?.is_some() {
            report.insert_error(format!("accounts.{index}.group_id"), "group_not_found");
        }
        bodies.push(account);
    }
    if !report.is_empty() {
        return Ok(Response::with_status(Status::BadRequest).json(api::Report::from(report)));
    }

    let accounts = bodies
        .into_iter()
        .map(|body| {
            let mut account = Account::default();
            body.apply(&mut account);
            account
        })
        .collect();
    let count = ctx.database.append_accounts(user.id, accounts)?;
    Ok(Response::with_json(api::AccountBatchCreateResponse {
        count: count as i64,
    }))
}

pub(crate) fn users_accounts_reorder(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_update)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let body = match req.parse_body::<api::ReorderBody>() {
        Ok(body) => body,
        Err(e) => return Ok(Response::with_status(e)),
    };
    reorder_rows(&ctx.database, "accounts", user.id, &body.ids)?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Account handlers
pub(crate) fn accounts_show(req: &Request, ctx: &Context) -> Result<Response> {
    let account = match find_account(req, ctx)? {
        Ok(account) => account,
        Err(res) => return Ok(res),
    };
    Ok(Response::with_json(api::Account::from(account)))
}

pub(crate) fn accounts_update(req: &Request, ctx: &Context) -> Result<Response> {
    let mut account = match find_account(req, ctx)? {
        Ok(account) => account,
        Err(res) => return Ok(res),
    };
    let body = parse_body!(req, api::AccountCreateBody, AccountCreateBody);
    if let Some(res) = check_group(ctx, account.user_id, body.group_id)? {
        return Ok(res);
    }

    body.apply(&mut account);
    account.updated_at = Timestamp::now();
    execute_args!(
        ctx.database,
        "UPDATE accounts SET group_id = :group_id, otp_type = :otp_type, service = :service, account = :account, secret = :secret, algorithm = :algorithm, digits = :digits, period = :period, counter = :counter, icon = :icon, updated_at = :updated_at WHERE id = :id",
        Args {
            group_id: account.group_id,
            otp_type: account.otp_type,
            service: account.service.clone(),
            account: account.account.clone(),
            secret: account.secret.clone(),
            algorithm: account.algorithm,
            digits: account.digits,
            period: account.period,
            counter: account.counter,
            icon: account.icon.clone(),
            updated_at: account.updated_at,
            id: account.id
        }
    )?;
    Ok(Response::with_json(api::Account::from(account)))
}

pub(crate) fn accounts_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let account = match find_account(req, ctx)? {
        Ok(account) => account,
        Err(res) => return Ok(res),
    };
    ctx.database
        .transaction(|db| delete_synced(db, "accounts", account.user_id, account.id))?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn accounts_otp(req: &Request, ctx: &Context) -> Result<Response> {
    let account = match find_account(req, ctx)? {
        Ok(account) => account,
        Err(res) => return Ok(res),
    };
    let now = Timestamp::now();
    let (code, counter) = account.to_otp().code(now.as_second() as u64)?;
    let response = if account.otp_type == OtpType::Hotp {
        // Every HOTP code is only used once, so the next request gets the next code
        execute_args!(
            ctx.database,
            "UPDATE accounts SET counter = counter + 1, updated_at = :updated_at WHERE id = :id",
            Args {
                updated_at: now,
                id: account.id
            }
        )?;
        api::AccountOtpResponse {
            code,
            expires_at: None,
            counter: Some(counter as i64),
        }
    } else {
        api::AccountOtpResponse {
            code,
            expires_at: Some(Timestamp::from_second(
                (counter as i64 + 1) * account.period,
            )?),
            counter: None,
        }
    };
    Ok(Response::with_json(response))
}

// MARK: Utils
fn find_account(req: &Request, ctx: &Context) -> Result<Result<Account, Response>> {
    let Some(auth_user) = ctx.auth.user.as_ref() else {
        return Ok(Err(Response::with_status(Status::Unauthorized)));
    };
    let Some(account_id) = parse_path_id(req, "account_id") else {
        return Ok(Err(Response::with_status(Status::BadRequest)));
    };
    let Some(account) = ctx
        .database
        .query::<Account>(
            format!(
                "SELECT {} FROM accounts WHERE id = ? LIMIT 1",
                Account::columns()
            ),
            account_id,
        )?
        .next()
        .transpose()?
    else {
        return Ok(Err(Response::with_status(Status::NotFound)));
    };
    if !policies::can_access(auth_user, &account) {
        // Normal users can't see whether an account of another user exists
        return Ok(Err(Response::with_status(Status::NotFound)));
    }
    Ok(Ok(account))
}

// The group of an account must belong to the same user
fn check_group(ctx: &Context, user_id: Uuid, group_id: Option<Uuid>) -> Result<Option<Response>> {
    let Some(group_id) = group_id else {
        return Ok(None);
    };
    let count = ctx.database.query_some::<i64>(
        "SELECT COUNT(id) FROM groups WHERE id = ? AND user_id = ?",
        (group_id, user_id),
    )?;
    if count != 0 {
        return Ok(None);
    }
    let mut report = validate::Report::new();
    report.insert_error("group_id", "group_not_found");
    Ok(Some(
        Response::with_status(Status::BadRequest).json(api::Report::from(report)),
    ))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use small_auth::UserRole;

    use super::*;
    use crate::models::Group;
    use crate::router;
    use crate::test_utils::{
        create_test_user_with_session, create_test_user_with_session_and_role, insert_test_account,
    };

    fn get(router: &small_router::Router<Context>, url: String, token: &str) -> Response {
        router.handle(&Request::get(url).header("Authorization", format!("Bearer {token}")))
    }

    fn send_json(
        router: &small_router::Router<Context>,
        req: Request,
        token: &str,
        body: &str,
    ) -> Response {
        router.handle(
            &req.header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        )
    }

    fn list(
        router: &small_router::Router<Context>,
        user_id: Uuid,
        token: &str,
    ) -> Vec<api::Account> {
        let res = get(
            router,
            format!("http://localhost/api/users/{user_id}/accounts"),
            token,
        );
        assert_eq!(res.status, Status::Ok);
        serde_json::from_slice::<api::AccountIndexResponse>(&res.body)
            .unwrap()
            .data
    }

    #[test]
    fn test_users_accounts_index() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        assert!(list(&router, user.id, &token).is_empty());

        insert_test_account(&ctx, user.id, "GitHub");
        let accounts = list(&router, user.id, &token);
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].service, "GitHub");
        assert_eq!(accounts[0].secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn test_users_accounts_index_other_user_forbidden() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let (other, _) = create_test_user_with_session(&ctx);
        let res = get(
            &router,
            format!("http://localhost/api/users/{}/accounts", other.id),
            &token,
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_users_accounts_index_admin_can_see_any_user() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, admin_token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let (user, _) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "GitHub");
        assert_eq!(list(&router, user.id, &admin_token).len(), 1);
    }

    #[test]
    fn test_users_accounts_create() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "Existing");

        let res = send_json(
            &router,
            Request::post(format!("http://localhost/api/users/{}/accounts", user.id)),
            &token,
            r#"{"otpType":"totp","service":"GitHub","account":"bastiaan","secret":"jbsw y3dp-ehpk 3pxp","digits":8}"#,
        );
        assert_eq!(res.status, Status::Created);
        let account = serde_json::from_slice::<api::Account>(&res.body).unwrap();
        assert_eq!(account.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(account.digits, 8);
        assert_eq!(account.period, 30);
        assert!(account.algorithm == api::OtpAlgorithm::Sha1);

        // The new account comes last
        let accounts = list(&router, user.id, &token);
        assert_eq!(accounts[0].service, "Existing");
        assert_eq!(accounts[1].service, "GitHub");
    }

    #[test]
    fn test_users_accounts_create_steam_has_five_digits() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let res = send_json(
            &router,
            Request::post(format!("http://localhost/api/users/{}/accounts", user.id)),
            &token,
            r#"{"otpType":"steam","service":"Steam","secret":"JBSWY3DPEHPK3PXP","digits":6}"#,
        );
        assert_eq!(res.status, Status::Created);
        let account = serde_json::from_slice::<api::Account>(&res.body).unwrap();
        assert_eq!(account.digits, 5);
    }

    #[test]
    fn test_users_accounts_create_validation() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let res = send_json(
            &router,
            Request::post(format!("http://localhost/api/users/{}/accounts", user.id)),
            &token,
            r#"{"otpType":"totp","service":"","secret":"not base32!","digits":3,"icon":"https://example.com/icon.png"}"#,
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        for field in ["service", "secret", "digits", "icon"] {
            assert!(report.0.contains_key(field), "missing error for {field}");
        }
    }

    #[test]
    fn test_users_accounts_create_group_of_other_user() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (other, _) = create_test_user_with_session(&ctx);
        let group = Group {
            user_id: other.id,
            name: "Work".to_string(),
            ..Default::default()
        };
        ctx.database.insert_group(group.clone()).unwrap();

        let res = send_json(
            &router,
            Request::post(format!("http://localhost/api/users/{}/accounts", user.id)),
            &token,
            &format!(
                r#"{{"otpType":"totp","service":"GitHub","secret":"JBSWY3DPEHPK3PXP","groupId":"{}"}}"#,
                group.id
            ),
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_users_accounts_batch() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "Existing");

        let res = send_json(
            &router,
            Request::post(format!(
                "http://localhost/api/users/{}/accounts/batch",
                user.id
            )),
            &token,
            r#"{"accounts":[
                {"otpType":"totp","service":"First","secret":"JBSWY3DPEHPK3PXP"},
                {"otpType":"hotp","service":"Second","secret":"JBSWY3DPEHPK3PXP","counter":5}
            ]}"#,
        );
        assert_eq!(res.status, Status::Ok);
        let response =
            serde_json::from_slice::<api::AccountBatchCreateResponse>(&res.body).unwrap();
        assert_eq!(response.count, 2);

        let services = list(&router, user.id, &token)
            .into_iter()
            .map(|a| a.service)
            .collect::<Vec<_>>();
        assert_eq!(services, ["Existing", "First", "Second"]);
    }

    #[test]
    fn test_users_accounts_batch_invalid_creates_nothing() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let res = send_json(
            &router,
            Request::post(format!(
                "http://localhost/api/users/{}/accounts/batch",
                user.id
            )),
            &token,
            r#"{"accounts":[
                {"otpType":"totp","service":"First","secret":"JBSWY3DPEHPK3PXP"},
                {"otpType":"totp","service":"Second","secret":"!!!"}
            ]}"#,
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        assert!(report.0.contains_key("accounts.1.secret"));
        assert!(list(&router, user.id, &token).is_empty());
    }

    #[test]
    fn test_users_accounts_reorder() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let a = insert_test_account(&ctx, user.id, "A");
        let b = insert_test_account(&ctx, user.id, "B");
        let c = insert_test_account(&ctx, user.id, "C");

        let res = send_json(
            &router,
            Request::put(format!(
                "http://localhost/api/users/{}/accounts/reorder",
                user.id
            )),
            &token,
            &format!(r#"{{"ids":["{}","{}"]}}"#, c.id, a.id),
        );
        assert_eq!(res.status, Status::NoContent);
        let ids = list(&router, user.id, &token)
            .into_iter()
            .map(|a| a.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, [c.id, a.id, b.id]);
    }

    #[test]
    fn test_accounts_show_update_delete() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let account = insert_test_account(&ctx, user.id, "GitHub");
        let url = format!("http://localhost/api/accounts/{}", account.id);

        let res = get(&router, url.clone(), &token);
        assert_eq!(res.status, Status::Ok);

        let res = send_json(
            &router,
            Request::put(url.clone()),
            &token,
            r#"{"otpType":"totp","service":"GitLab","secret":"JBSWY3DPEHPK3PXP","algorithm":"sha512","icon":"data:image/png;base64,iVBORw0KGgo="}"#,
        );
        assert_eq!(res.status, Status::Ok);
        let updated = serde_json::from_slice::<api::Account>(&res.body).unwrap();
        assert_eq!(updated.service, "GitLab");
        assert!(updated.algorithm == api::OtpAlgorithm::Sha512);
        assert_eq!(
            updated.icon.as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );

        let res = router.handle(
            &Request::delete(url.clone()).header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NoContent);
        assert_eq!(get(&router, url, &token).status, Status::NotFound);
    }

    #[test]
    fn test_accounts_show_other_user_not_found() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let (other, _) = create_test_user_with_session(&ctx);
        let account = insert_test_account(&ctx, other.id, "GitHub");
        let res = get(
            &router,
            format!("http://localhost/api/accounts/{}", account.id),
            &token,
        );
        assert_eq!(res.status, Status::NotFound);
        let res = get(
            &router,
            "http://localhost/api/accounts/invalid".to_string(),
            &token,
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_accounts_otp_totp() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let account = insert_test_account(&ctx, user.id, "GitHub");
        let res = router.handle(
            &Request::post(format!("http://localhost/api/accounts/{}/otp", account.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let otp = serde_json::from_slice::<api::AccountOtpResponse>(&res.body).unwrap();
        assert_eq!(otp.code.len(), 6);
        assert!(otp.expires_at.unwrap() > Timestamp::now());
        assert!(otp.counter.is_none());
    }

    #[test]
    fn test_accounts_otp_hotp_increments_counter() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let account = Account {
            user_id: user.id,
            otp_type: OtpType::Hotp,
            service: "HOTP".to_string(),
            // Base32 of the RFC 4226 test secret
            secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".to_string(),
            ..Default::default()
        };
        ctx.database.insert_account(account.clone()).unwrap();

        for (counter, code) in ["755224", "287082"].iter().enumerate() {
            let res = router.handle(
                &Request::post(format!("http://localhost/api/accounts/{}/otp", account.id))
                    .header("Authorization", format!("Bearer {token}")),
            );
            let otp = serde_json::from_slice::<api::AccountOtpResponse>(&res.body).unwrap();
            assert_eq!(otp.code, *code);
            assert_eq!(otp.counter, Some(counter as i64));
        }
        let accounts = list(&router, user.id, &token);
        assert_eq!(accounts[0].counter, 2);
    }
}

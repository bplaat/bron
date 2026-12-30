/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use jiff::Timestamp;
use small_http::{Request, Response};
use small_web_framework::{User, find_target_user, policies as user_policies, resolve_language};
use uuid::Uuid;

use crate::api;
use crate::context::Context;
use crate::models::Account;

// MARK: Handlers
pub(crate) fn users_exports_2fauth(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_show)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let accounts = user_accounts(ctx, user.id)?
        .iter()
        .map(|account| (account.id.to_string(), account.to_otp()))
        .collect::<Vec<_>>();
    let datetime = Timestamp::now();
    let export = plaat2fa_shared::export_twofauth(
        accounts.iter().map(|(id, account)| (id.as_str(), account)),
        datetime.to_string(),
    );
    let data = export
        .data
        .into_iter()
        .map(|account| api::TwoFAuthExportAccount {
            otp_type: account.otp_type.to_string(),
            account: account.account,
            service: account.service,
            icon: account.icon,
            icon_mime: account.icon_mime,
            icon_file: account.icon_file,
            secret: account.secret,
            digits: account.digits,
            algorithm: account.algorithm.to_string(),
            period: account.period,
            counter: account.counter,
            legacy_uri: account.legacy_uri,
        })
        .collect();
    let export = api::TwoFAuthExport {
        app: export.app.to_string(),
        schema: export.schema,
        datetime,
        data,
    };
    send_export_alert(req, ctx, &user)?;
    Ok(Response::with_json(export).header(
        "Content-Disposition",
        "attachment; filename=\"plaat2fa-export.json\"",
    ))
}

pub(crate) fn users_exports_otpauth(req: &Request, ctx: &Context) -> Result<Response> {
    let user = match find_target_user(req, &ctx.auth, user_policies::can_show)? {
        Ok(user) => user,
        Err(res) => return Ok(res),
    };
    let accounts = user_accounts(ctx, user.id)?
        .iter()
        .map(Account::to_otp)
        .collect::<Vec<_>>();
    send_export_alert(req, ctx, &user)?;
    Ok(
        Response::with_header("Content-Type", "text/plain; charset=utf-8")
            .header(
                "Content-Disposition",
                "attachment; filename=\"plaat2fa-export.txt\"",
            )
            .body(plaat2fa_shared::export_otpauth(&accounts)),
    )
}

// MARK: Utils
fn user_accounts(ctx: &Context, user_id: Uuid) -> Result<Vec<Account>> {
    Ok(ctx
        .database
        .query::<Account>(
            format!(
                "SELECT {} FROM accounts WHERE user_id = ? ORDER BY position ASC, created_at ASC",
                Account::columns()
            ),
            user_id,
        )?
        .collect::<Result<Vec<_>, _>>()?)
}

/// Mail the user that all their secrets left the server
fn send_export_alert(req: &Request, ctx: &Context, user: &User) -> Result<()> {
    if !ctx
        .auth
        .record_attempt(&format!("export-alert:{}", user.id))
    {
        return Ok(());
    }
    let (name, ip) = (&user.first_name, ctx.auth.client_ip(req));
    let (subject, body) = if resolve_language(&user.language, req.headers.get("Accept-Language"))
        == "nl"
    {
        (
            "Je Plaat2FA codes zijn geëxporteerd",
            format!(
                "Hoi {name},\n\nAlle geheime sleutels van je Plaat2FA account zijn zojuist geëxporteerd vanaf IP-adres {ip}.\n\nWas jij dit niet? Verander je wachtwoord en stel tweestapsverificatie opnieuw in bij je accounts.\n"
            ),
        )
    } else {
        (
            "Your Plaat2FA codes were exported",
            format!(
                "Hi {name},\n\nAll secrets of your Plaat2FA account were just exported from IP address {ip}.\n\nIf this wasn't you, change your password and set up two-factor authentication again for your accounts.\n"
            ),
        )
    };
    ctx.auth.send_mail(user, subject, body)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use small_http::Status;

    use super::*;
    use crate::context::DatabaseHelpers;
    use crate::models::OtpType;
    use crate::test_utils::{create_test_user_with_session, insert_test_account};
    use crate::{imports, router};

    #[test]
    fn test_exports_2fauth_roundtrip() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "GitHub");
        ctx.database
            .insert_account(Account {
                user_id: user.id,
                otp_type: OtpType::Hotp,
                service: "Bank".to_string(),
                secret: "GEZDGNBVGY3TQOJQ".to_string(),
                counter: 7,
                icon: Some("data:image/jpeg;base64,/9j/4AAQ".to_string()),
                position: 1,
                ..Default::default()
            })
            .unwrap();

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/exports/2fauth",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let export = serde_json::from_slice::<api::TwoFAuthExport>(&res.body).unwrap();
        assert_eq!(export.schema, 1);
        assert_eq!(export.data.len(), 2);
        assert_eq!(export.data[1].otp_type, "hotp");
        assert_eq!(export.data[1].counter, Some(7));
        assert_eq!(export.data[1].period, None);
        assert_eq!(export.data[1].icon_mime.as_deref(), Some("image/jpeg"));

        // The export can be imported again
        let (_, accounts) = imports::parse(&String::from_utf8(res.body).unwrap()).unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[1].service, "Bank");
        assert_eq!(accounts[1].counter, 7);
        assert_eq!(
            accounts[1].icon.as_deref(),
            Some("data:image/jpeg;base64,/9j/4AAQ")
        );
    }

    #[test]
    fn test_exports_otpauth() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        insert_test_account(&ctx, user.id, "GitHub");

        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/exports/otpauth",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let body = String::from_utf8(res.body).unwrap();
        assert_eq!(
            body,
            "otpauth://totp/GitHub:test%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&algorithm=SHA1&digits=6&period=30\n"
        );

        // The user hears about every export
        let mails = ctx.auth.mailer.sent();
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].to, user.email);
        assert_eq!(mails[0].subject, "Your Plaat2FA codes were exported");
    }

    #[test]
    fn test_exports_other_user_forbidden() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let (other, _) = create_test_user_with_session(&ctx);
        let res = router.handle(
            &Request::get(format!(
                "http://localhost/api/users/{}/exports/otpauth",
                other.id
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Forbidden);
    }
}

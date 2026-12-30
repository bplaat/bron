/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Result, bail};
use otp::{Account, OtpAlgorithm, OtpType, STEAM_DIGITS, normalize_secret, parse_otpauth_uri};
use serde::Deserialize;

use super::icon_data_url;

#[derive(Deserialize)]
struct Export {
    data: Vec<ExportAccount>,
}

#[derive(Deserialize)]
struct ExportAccount {
    uri: Option<String>,
    legacy_uri: Option<String>,
    otp_type: Option<String>,
    service: Option<String>,
    account: Option<String>,
    secret: Option<String>,
    algorithm: Option<String>,
    digits: Option<i64>,
    period: Option<i64>,
    counter: Option<i64>,
    icon_mime: Option<String>,
    icon_file: Option<String>,
}

/// Parse a 2FAuth JSON export, also the otpauth variant that only has an uri per account
pub(super) fn parse(json: serde_json::Value) -> Result<Vec<Account>> {
    let export = serde_json::from_value::<Export>(json)?;
    export.data.into_iter().map(parse_account).collect()
}

fn parse_account(item: ExportAccount) -> Result<Account> {
    let icon = icon_data_url(item.icon_mime.as_deref(), item.icon_file.as_deref());
    let Some(secret) = item.secret else {
        let Some(uri) = item.uri.or(item.legacy_uri) else {
            bail!("Account without secret");
        };
        return Ok(Account {
            icon,
            ..parse_otpauth_uri(&uri)?
        });
    };

    let defaults = Account::default();
    let otp_type = match item.otp_type.as_deref().unwrap_or("totp") {
        "totp" => OtpType::Totp,
        "hotp" => OtpType::Hotp,
        "steamtotp" | "steam" => OtpType::Steam,
        other => bail!("Unknown OTP type: {other}"),
    };
    Ok(Account {
        otp_type,
        service: item.service.unwrap_or_default(),
        account: item.account.unwrap_or_default(),
        secret: normalize_secret(&secret),
        algorithm: match item.algorithm {
            Some(algorithm) => OtpAlgorithm::parse(&algorithm)?,
            None => defaults.algorithm,
        },
        digits: if otp_type == OtpType::Steam {
            STEAM_DIGITS
        } else {
            item.digits.unwrap_or(defaults.digits)
        },
        period: item.period.unwrap_or(defaults.period),
        counter: item.counter.unwrap_or(defaults.counter),
        icon,
    })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use otp::{OtpAlgorithm, OtpType};

    use crate::{ImportFormat, parse_import as parse};

    #[test]
    fn test_parse_twofauth() {
        let (format, accounts) = parse(
            r#"{"app":"2fauth_v5.4.3","schema":1,"datetime":"2025-01-01T00:00:00.000000Z","data":[
                {"otp_type":"totp","account":"bastiaan","service":"GitHub","icon":"a.png","icon_mime":"image/png","icon_file":"iVBORw0KGgo=","secret":"jbswy3dpehpk3pxp","digits":8,"algorithm":"sha256","period":60,"counter":null,"legacy_uri":"otpauth://totp/GitHub:bastiaan?secret=JBSWY3DPEHPK3PXP"},
                {"otp_type":"hotp","account":"","service":"Bank","icon":null,"icon_mime":null,"icon_file":null,"secret":"JBSWY3DPEHPK3PXP","digits":6,"algorithm":"sha1","period":null,"counter":12,"legacy_uri":""},
                {"otp_type":"steamtotp","account":"gaben","service":"Steam","secret":"JBSWY3DPEHPK3PXP","digits":5,"algorithm":"sha1","period":30,"counter":null}
            ]}"#,
        )
        .unwrap();
        assert!(format == ImportFormat::Twofauth);
        assert_eq!(accounts.len(), 3);
        assert_eq!(accounts[0].service, "GitHub");
        assert_eq!(accounts[0].secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(accounts[0].algorithm, OtpAlgorithm::Sha256);
        assert_eq!(accounts[0].digits, 8);
        assert_eq!(accounts[0].period, 60);
        assert_eq!(
            accounts[0].icon.as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
        assert_eq!(accounts[1].otp_type, OtpType::Hotp);
        assert_eq!(accounts[1].counter, 12);
        assert_eq!(accounts[1].period, 30);
        assert_eq!(accounts[2].otp_type, OtpType::Steam);
    }

    #[test]
    fn test_parse_twofauth_otpauth_variant() {
        let (_, accounts) = parse(
            r#"{"app":"2fauth_v5.4.3","datetime":"2025-01-01T00:00:00Z","data":[{"uri":"otpauth://totp/GitHub:bastiaan?secret=JBSWY3DPEHPK3PXP"}]}"#,
        )
        .unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].account, "bastiaan");
    }
}

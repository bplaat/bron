/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use base64::prelude::*;
use otp::{Account, OtpType, build_otpauth_uri};
use serde::Serialize;

// Version of 2FAuth whose export format is written
const TWOFAUTH_APP: &str = "2fauth_v5.4.3";

/// A 2FAuth JSON export
#[derive(Serialize)]
pub struct TwoFAuthExport {
    /// 2FAuth version that wrote the export
    pub app: &'static str,
    /// Export schema version
    pub schema: i64,
    /// RFC 3339 time of the export
    pub datetime: String,
    /// Exported accounts
    pub data: Vec<TwoFAuthExportAccount>,
}

/// An account of a 2FAuth JSON export
#[derive(Serialize)]
pub struct TwoFAuthExportAccount {
    /// OTP type: totp, hotp or steamtotp
    pub otp_type: &'static str,
    /// Account name
    pub account: String,
    /// Service name
    pub service: String,
    /// Icon file name
    pub icon: Option<String>,
    /// Icon MIME type
    pub icon_mime: Option<String>,
    /// Base64 icon data
    pub icon_file: Option<String>,
    /// Base32 secret
    pub secret: String,
    /// Code length
    pub digits: i64,
    /// Lowercase algorithm name
    pub algorithm: &'static str,
    /// TOTP period
    pub period: Option<i64>,
    /// HOTP counter
    pub counter: Option<i64>,
    /// otpauth link of the account
    pub legacy_uri: String,
}

/// Export accounts with their ids as 2FAuth JSON, the datetime is an RFC 3339 timestamp
pub fn export_twofauth<'a>(
    accounts: impl IntoIterator<Item = (&'a str, &'a Account)>,
    datetime: impl Into<String>,
) -> TwoFAuthExport {
    let data = accounts
        .into_iter()
        .map(|(id, account)| {
            // Icons are data URLs: data:{mime};base64,{data}
            let icon = account.icon.as_deref().and_then(|icon| {
                let (mime, data) = icon.strip_prefix("data:")?.split_once(";base64,")?;
                BASE64_STANDARD.decode(data).ok()?;
                Some((mime.to_string(), data.to_string()))
            });
            let is_hotp = account.otp_type == OtpType::Hotp;
            TwoFAuthExportAccount {
                otp_type: match account.otp_type {
                    OtpType::Totp => "totp",
                    OtpType::Hotp => "hotp",
                    OtpType::Steam => "steamtotp",
                },
                account: account.account.clone(),
                service: account.service.clone(),
                icon: icon.as_ref().map(|(mime, _)| {
                    let extension = match mime.as_str() {
                        "image/jpeg" => "jpg",
                        mime => mime.trim_start_matches("image/"),
                    };
                    format!("{id}.{extension}")
                }),
                icon_mime: icon.as_ref().map(|(mime, _)| mime.clone()),
                icon_file: icon.map(|(_, data)| data),
                secret: account.secret.clone(),
                digits: account.digits,
                algorithm: account.algorithm.as_str(),
                period: (!is_hotp).then_some(account.period),
                counter: is_hotp.then_some(account.counter),
                legacy_uri: build_otpauth_uri(account),
            }
        })
        .collect();
    TwoFAuthExport {
        app: TWOFAUTH_APP,
        schema: 1,
        datetime: datetime.into(),
        data,
    }
}

/// Export accounts as a list of otpauth links, one per line
pub fn export_otpauth<'a>(accounts: impl IntoIterator<Item = &'a Account>) -> String {
    accounts
        .into_iter()
        .map(|account| build_otpauth_uri(account) + "\n")
        .collect()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use otp::OtpAlgorithm;

    use super::*;
    use crate::{ImportFormat, parse_import};

    fn accounts() -> Vec<Account> {
        vec![
            Account {
                service: "GitHub".to_string(),
                account: "bastiaan".to_string(),
                secret: "JBSWY3DPEHPK3PXP".to_string(),
                algorithm: OtpAlgorithm::Sha256,
                icon: Some("data:image/png;base64,iVBORw0KGgo=".to_string()),
                ..Default::default()
            },
            Account {
                otp_type: OtpType::Hotp,
                service: "Bank".to_string(),
                secret: "GEZDGNBVGY3TQOJQ".to_string(),
                counter: 7,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn test_export_twofauth_roundtrip() {
        let accounts = accounts();
        let export = export_twofauth(
            [("a", &accounts[0]), ("b", &accounts[1])],
            "2026-01-01T00:00:00Z",
        );
        let json = serde_json::to_value(&export).unwrap();
        assert_eq!(json["schema"], 1);
        assert_eq!(json["data"][0]["icon"], "a.png");
        assert_eq!(json["data"][1]["otp_type"], "hotp");
        assert!(json["data"][1]["period"].is_null());

        let (format, imported) = parse_import(&json.to_string()).unwrap();
        assert_eq!(format, ImportFormat::Twofauth);
        assert_eq!(imported, accounts);
    }

    #[test]
    fn test_export_otpauth_roundtrip() {
        let mut accounts = accounts();
        let (format, imported) = parse_import(&export_otpauth(&accounts)).unwrap();
        assert_eq!(format, ImportFormat::Otpauth);
        accounts[0].icon = None;
        assert_eq!(imported, accounts);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Context as _, Result, bail};
use otp::{Account, parse_otpauth_uri};
use serde::{Deserialize, Serialize};

use crate::is_icon_data_url;

mod google_authenticator;
mod twofauth;

/// Format of an imported backup
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFormat {
    /// 2FAuth JSON export
    Twofauth,
    /// Google Authenticator export QR code links
    GoogleAuthenticator,
    /// List of otpauth links
    Otpauth,
}

/// Detect the format of a backup and parse its accounts, which all can generate codes
pub fn parse_import(content: &str) -> Result<(ImportFormat, Vec<Account>)> {
    let (format, accounts) = parse_accounts(content.trim())?;
    for account in &accounts {
        account
            .validate()
            .with_context(|| format!("Invalid account {}", account.service))?;
    }
    Ok((format, accounts))
}

fn parse_accounts(content: &str) -> Result<(ImportFormat, Vec<Account>)> {
    if content.starts_with('{') {
        let json = serde_json::from_str::<serde_json::Value>(content)?;
        if json.get("data").is_some() {
            return Ok((ImportFormat::Twofauth, twofauth::parse(json)?));
        }
        bail!("Unknown backup format");
    }

    // One otpauth or otpauth-migration URI per line
    let lines = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    if lines.is_empty() {
        bail!("Nothing to import");
    }
    let mut accounts = Vec::new();
    let mut is_migration = false;
    for line in lines {
        if line.starts_with("otpauth-migration://") {
            is_migration = true;
            accounts.extend(google_authenticator::parse(line)?);
        } else {
            accounts.push(parse_otpauth_uri(line)?);
        }
    }
    Ok((
        if is_migration {
            ImportFormat::GoogleAuthenticator
        } else {
            ImportFormat::Otpauth
        },
        accounts,
    ))
}

// Build an icon data URL, unsupported or too big icons are skipped
fn icon_data_url(mime: Option<&str>, base64_data: Option<&str>) -> Option<String> {
    let url = format!("data:{};base64,{}", mime?, base64_data?);
    is_icon_data_url(&url).then_some(url)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use otp::OtpType;

    use super::*;

    fn parse(content: &str) -> Result<(ImportFormat, Vec<Account>)> {
        parse_import(content)
    }

    #[test]
    fn test_parse_otpauth_list() {
        let (format, accounts) = parse(
            "otpauth://totp/GitHub:bastiaan?secret=JBSWY3DPEHPK3PXP\n\n  otpauth://hotp/Example?secret=JBSWY3DPEHPK3PXP&counter=3  \n",
        )
        .unwrap();
        assert!(format == ImportFormat::Otpauth);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].service, "GitHub");
        assert_eq!(accounts[1].otp_type, OtpType::Hotp);
    }

    #[test]
    fn test_parse_errors() {
        assert!(parse("").is_err());
        assert!(parse("{}").is_err());
        assert!(parse("{invalid json").is_err());
        assert!(parse("hello world").is_err());
        assert!(
            parse(r#"{"data":[{"service":"A","secret":"JBSWY3DPEHPK3PXP","digits":0}]}"#).is_err()
        );
    }

    #[test]
    fn test_icon_data_url() {
        assert_eq!(
            icon_data_url(Some("image/png"), Some("iVBORw0KGgo=")).as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
        assert!(icon_data_url(Some("image/svg+xml"), Some("PHN2Zy8+")).is_none());
        assert!(icon_data_url(Some("image/png"), Some("not base64!")).is_none());
        assert!(icon_data_url(None, Some("iVBORw0KGgo=")).is_none());
    }
}

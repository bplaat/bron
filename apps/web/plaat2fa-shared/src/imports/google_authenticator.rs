/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Context as _, Result, bail};
use base64::prelude::*;
use otp::{Account, OtpAlgorithm, OtpType, base32_encode};

/// Parse a Google Authenticator export QR code URI: `otpauth-migration://offline?data=...`,
/// the data is a Base64 protobuf `MigrationPayload` message
pub(super) fn parse(uri: &str) -> Result<Vec<Account>> {
    let data = uri
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("data="))
        .context("Migration URI without data")?;
    let data = data
        .replace("%2B", "+")
        .replace("%2F", "/")
        .replace("%3D", "=");
    let payload = BASE64_STANDARD
        .decode(data.as_bytes())
        .context("Invalid migration data")?;

    let mut accounts = Vec::new();
    for field in Fields::new(&payload) {
        // MigrationPayload.otp_parameters = 1
        if let (1, Value::Bytes(bytes)) = field? {
            accounts.push(parse_otp_parameters(bytes)?);
        }
    }
    Ok(accounts)
}

fn parse_otp_parameters(message: &[u8]) -> Result<Account> {
    let mut account = Account::default();
    let mut name = String::new();
    for field in Fields::new(message) {
        match field? {
            (1, Value::Bytes(secret)) => account.secret = base32_encode(secret),
            (2, Value::Bytes(value)) => name = String::from_utf8_lossy(value).into_owned(),
            (3, Value::Bytes(value)) => {
                account.service = String::from_utf8_lossy(value).into_owned()
            }
            (4, Value::Varint(value)) => {
                account.algorithm = match value {
                    0 | 1 => OtpAlgorithm::Sha1,
                    2 => OtpAlgorithm::Sha256,
                    3 => OtpAlgorithm::Sha512,
                    _ => bail!("Unsupported algorithm"),
                }
            }
            (5, Value::Varint(value)) => account.digits = if value == 2 { 8 } else { 6 },
            (6, Value::Varint(value)) => {
                account.otp_type = if value == 1 {
                    OtpType::Hotp
                } else {
                    OtpType::Totp
                }
            }
            (7, Value::Varint(value)) => account.counter = value as i64,
            _ => {}
        }
    }
    if account.secret.is_empty() {
        bail!("Migration account without secret");
    }

    // The name can contain the issuer as prefix
    let name = match name.split_once(':') {
        Some((issuer, rest)) if account.service.is_empty() || issuer == account.service => {
            account.service = issuer.trim().to_string();
            rest.trim().to_string()
        }
        _ => name,
    };
    if account.service.is_empty() {
        account.service = name;
    } else {
        account.account = name;
    }
    Ok(account)
}

// MARK: Protobuf reader
enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

struct Fields<'a> {
    data: &'a [u8],
}

impl<'a> Fields<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.data.split_first().context("Truncated varint")?;
            self.data = rest;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        bail!("Varint too long")
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.data.len() {
            bail!("Truncated field");
        }
        let (bytes, rest) = self.data.split_at(len);
        self.data = rest;
        Ok(bytes)
    }

    fn next_field(&mut self) -> Result<(u64, Option<Value<'a>>)> {
        let key = self.varint()?;
        let value = match key & 7 {
            0 => Some(Value::Varint(self.varint()?)),
            1 => self.take(8).map(|_| None)?,
            2 => {
                let len = self.varint()? as usize;
                Some(Value::Bytes(self.take(len)?))
            }
            5 => self.take(4).map(|_| None)?,
            _ => bail!("Unsupported protobuf wire type"),
        };
        Ok((key >> 3, value))
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.data.is_empty() {
            match self.next_field() {
                Ok((number, Some(value))) => return Some(Ok((number, value))),
                Ok((_, None)) => continue,
                Err(e) => {
                    self.data = &[];
                    return Some(Err(e));
                }
            }
        }
        None
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use base64::prelude::*;
    use otp::{OtpAlgorithm, OtpType};

    use crate::{ImportFormat, parse_import as parse};

    fn field_bytes(number: u8, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![(number << 3) | 2, bytes.len() as u8];
        out.extend_from_slice(bytes);
        out
    }

    fn field_varint(number: u8, value: u8) -> Vec<u8> {
        vec![number << 3, value]
    }

    fn otp_parameters(
        secret: &[u8],
        name: &str,
        issuer: &str,
        algorithm: u8,
        digits: u8,
        kind: u8,
    ) -> Vec<u8> {
        [
            field_bytes(1, secret),
            field_bytes(2, name.as_bytes()),
            field_bytes(3, issuer.as_bytes()),
            field_varint(4, algorithm),
            field_varint(5, digits),
            field_varint(6, kind),
        ]
        .concat()
    }

    #[test]
    fn test_parse_google_authenticator() {
        let payload = [
            field_bytes(
                1,
                &otp_parameters(
                    b"Hello!\xde\xad\xbe\xef",
                    "GitHub:bastiaan",
                    "GitHub",
                    1,
                    1,
                    2,
                ),
            ),
            field_bytes(1, &otp_parameters(b"12345678", "Bank", "", 3, 2, 1)),
            // MigrationPayload.version and batch fields are skipped
            field_varint(2, 1),
            field_varint(3, 1),
        ]
        .concat();
        let data = BASE64_STANDARD
            .encode(payload)
            .replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D");

        let (format, accounts) =
            parse(&format!("otpauth-migration://offline?data={data}")).unwrap();
        assert!(format == ImportFormat::GoogleAuthenticator);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].service, "GitHub");
        assert_eq!(accounts[0].account, "bastiaan");
        assert_eq!(accounts[0].secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(accounts[0].otp_type, OtpType::Totp);
        assert_eq!(accounts[0].digits, 6);
        assert_eq!(accounts[1].service, "Bank");
        assert_eq!(accounts[1].account, "");
        assert_eq!(accounts[1].otp_type, OtpType::Hotp);
        assert_eq!(accounts[1].algorithm, OtpAlgorithm::Sha512);
        assert_eq!(accounts[1].digits, 8);
    }

    #[test]
    fn test_parse_google_authenticator_invalid() {
        assert!(parse("otpauth-migration://offline").is_err());
        assert!(parse("otpauth-migration://offline?data=!!!").is_err());
        // Truncated length delimited field
        let data = BASE64_STANDARD.encode([0x0a, 0x10, 0x01]);
        assert!(parse(&format!("otpauth-migration://offline?data={data}")).is_err());
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::{Result, bail};
use hmac::hmac;
use sha1::Sha1;
use sha2::{Sha256, Sha512};

use crate::{Account, DIGITS, OtpAlgorithm, OtpType, STEAM_DIGITS};

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const STEAM_ALPHABET: &[u8; 26] = b"23456789BCDFGHJKMNPQRTVWXY";

// MARK: Base32
/// Decode a Base32 secret, ignoring case, spaces, dashes and padding
pub fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0);
    for c in input.bytes() {
        if matches!(c, b' ' | b'-' | b'=') {
            continue;
        }
        let value = BASE32_ALPHABET
            .iter()
            .position(|&a| a == c.to_ascii_uppercase())? as u32;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push((buffer >> bits) as u8);
        }
    }
    Some(output)
}

/// Encode bytes as unpadded Base32
pub fn base32_encode(input: &[u8]) -> String {
    let mut output = String::with_capacity(input.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0);
    for &byte in input {
        buffer = (buffer << 8) | byte as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(BASE32_ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        output.push(BASE32_ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    output
}

/// Normalize a Base32 secret to uppercase without spaces, dashes and padding
pub fn normalize_secret(secret: &str) -> String {
    secret
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '='))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

// MARK: Codes
/// Generate the HOTP code (RFC 4226) of a secret for a counter value
pub fn hotp(
    secret: &[u8],
    counter: u64,
    algorithm: OtpAlgorithm,
    digits: u32,
    steam: bool,
) -> String {
    let message = counter.to_be_bytes();
    let hash = match algorithm {
        OtpAlgorithm::Sha1 => hmac::<Sha1>(secret, &message).to_vec(),
        OtpAlgorithm::Sha256 => hmac::<Sha256>(secret, &message).to_vec(),
        OtpAlgorithm::Sha512 => hmac::<Sha512>(secret, &message).to_vec(),
    };
    let offset = (hash[hash.len() - 1] & 0xf) as usize;
    let mut value = u32::from_be_bytes([
        hash[offset] & 0x7f,
        hash[offset + 1],
        hash[offset + 2],
        hash[offset + 3],
    ]);
    if steam {
        (0..digits)
            .map(|_| {
                let c = STEAM_ALPHABET[(value % STEAM_ALPHABET.len() as u32) as usize];
                value /= STEAM_ALPHABET.len() as u32;
                c as char
            })
            .collect()
    } else {
        // Ten digits don't fit the modulus in a u32
        format!(
            "{:0width$}",
            value as u64 % 10u64.pow(digits),
            width = digits as usize
        )
    }
}

impl Account {
    /// Check that the account can generate codes: a valid secret, [`DIGITS`] digits, a positive
    /// period and a counter that isn't negative
    pub fn validate(&self) -> Result<()> {
        if base32_decode(&self.secret).is_none_or(|secret| secret.is_empty()) {
            bail!("Invalid secret");
        }
        if !DIGITS.contains(&self.digits) {
            bail!("Invalid digits: {}", self.digits);
        }
        if self.period < 1 {
            bail!("Invalid period: {}", self.period);
        }
        if self.counter < 0 {
            bail!("Invalid counter: {}", self.counter);
        }
        Ok(())
    }

    /// Generate the code of the account at a Unix time in seconds, returns the code and the
    /// counter value it used
    pub fn code(&self, unix_seconds: u64) -> Result<(String, u64)> {
        self.validate()?;
        let secret = base32_decode(&self.secret).unwrap_or_default();
        let counter = match self.otp_type {
            OtpType::Hotp => self.counter as u64,
            OtpType::Totp | OtpType::Steam => unix_seconds / self.period as u64,
        };
        let code = hotp(
            &secret,
            counter,
            self.algorithm,
            self.digits as u32,
            self.otp_type == OtpType::Steam,
        );
        Ok((code, counter))
    }
}

// MARK: Percent encoding
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = input
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            output.push(byte);
            i += 3;
            continue;
        }
        output.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn percent_encode(input: &str) -> String {
    input
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

// MARK: otpauth URI
/// Parse an `otpauth://` URI into an account
pub fn parse_otpauth_uri(uri: &str) -> Result<Account> {
    let Some(rest) = uri.trim().strip_prefix("otpauth://") else {
        bail!("Not an otpauth URI");
    };
    let (kind, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let (label, query) = rest.split_once('?').unwrap_or((rest, ""));
    let label = percent_decode(label);

    let mut account = Account {
        otp_type: match kind.to_ascii_lowercase().as_str() {
            "totp" => OtpType::Totp,
            "hotp" => OtpType::Hotp,
            "steam" => OtpType::Steam,
            _ => bail!("Unknown OTP type: {kind}"),
        },
        ..Default::default()
    };
    let (label_issuer, label_account) = match label.split_once(':') {
        Some((issuer, account)) => (Some(issuer.trim().to_string()), account.trim().to_string()),
        None => (None, label.trim().to_string()),
    };
    let has_label_issuer = label_issuer.is_some();
    account.account = label_account;
    account.service = label_issuer.unwrap_or_default();

    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = percent_decode(&value.replace('+', " "));
        match key.to_ascii_lowercase().as_str() {
            "secret" => account.secret = normalize_secret(&value),
            "issuer" if !value.is_empty() => account.service = value,
            "algorithm" => account.algorithm = OtpAlgorithm::parse(&value)?,
            "digits" => account.digits = value.parse()?,
            "period" => account.period = value.parse()?,
            "counter" => account.counter = value.parse()?,
            "encoder" if value.eq_ignore_ascii_case("steam") => account.otp_type = OtpType::Steam,
            _ => {}
        }
    }
    // Steam writes its Steam Guard secrets as plain TOTP URIs with issuer Steam
    if account.otp_type == OtpType::Totp && account.service.eq_ignore_ascii_case("Steam") {
        account.otp_type = OtpType::Steam;
    }
    if account.otp_type == OtpType::Steam {
        account.digits = STEAM_DIGITS;
    }
    if account.service.is_empty() {
        account.service = std::mem::take(&mut account.account);
    } else if !has_label_issuer && account.account == account.service {
        // A label of only the issuer, as accounts without account name are exported
        account.account.clear();
    }
    account.validate()?;
    Ok(account)
}

/// Build the `otpauth://` URI of an account
pub fn build_otpauth_uri(account: &Account) -> String {
    let label = if account.account.is_empty() {
        percent_encode(&account.service)
    } else {
        format!(
            "{}:{}",
            percent_encode(&account.service),
            percent_encode(&account.account)
        )
    };
    let mut uri = format!(
        "otpauth://{}/{label}?secret={}&issuer={}&algorithm={}&digits={}",
        account.otp_type.as_str(),
        account.secret,
        percent_encode(&account.service),
        account.algorithm.as_str().to_ascii_uppercase(),
        account.digits
    );
    match account.otp_type {
        OtpType::Hotp => uri.push_str(&format!("&counter={}", account.counter)),
        OtpType::Totp | OtpType::Steam => uri.push_str(&format!("&period={}", account.period)),
    }
    uri
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base32_roundtrip() {
        assert_eq!(
            base32_encode(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
        assert_eq!(
            base32_decode("gezd gnbv-gy3tqojq GEZDGNBVGY3TQOJQ====").unwrap(),
            b"12345678901234567890"
        );
        assert_eq!(base32_encode(b"f"), "MY");
        assert_eq!(base32_decode("MY").unwrap(), b"f");
        assert!(base32_decode("not base32!").is_none());
    }

    #[test]
    fn test_hotp_rfc4226() {
        let expected = [
            "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583",
            "399871", "520489",
        ];
        for (counter, code) in expected.iter().enumerate() {
            assert_eq!(
                hotp(
                    b"12345678901234567890",
                    counter as u64,
                    OtpAlgorithm::Sha1,
                    6,
                    false
                ),
                *code
            );
        }
    }

    #[test]
    fn test_totp_rfc6238() {
        let sha1_secret = b"12345678901234567890";
        let sha256_secret = b"12345678901234567890123456789012";
        let sha512_secret = b"1234567890123456789012345678901234567890123456789012345678901234";
        for (time, sha1, sha256, sha512) in [
            (59, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (2000000000, "69279037", "90698825", "38618901"),
        ] {
            let counter = time / 30;
            assert_eq!(
                hotp(sha1_secret, counter, OtpAlgorithm::Sha1, 8, false),
                sha1
            );
            assert_eq!(
                hotp(sha256_secret, counter, OtpAlgorithm::Sha256, 8, false),
                sha256
            );
            assert_eq!(
                hotp(sha512_secret, counter, OtpAlgorithm::Sha512, 8, false),
                sha512
            );
        }
    }

    #[test]
    fn test_steam_code() {
        let code = hotp(b"12345678901234567890", 1, OtpAlgorithm::Sha1, 5, true);
        assert_eq!(code.len(), 5);
        assert!(code.bytes().all(|c| STEAM_ALPHABET.contains(&c)));
    }

    #[test]
    fn test_account_code() {
        let account = Account {
            secret: base32_encode(b"12345678901234567890"),
            digits: 8,
            ..Default::default()
        };
        let (code, counter) = account.code(59).unwrap();
        assert_eq!(code, "94287082");
        assert_eq!(counter, 1);

        let account = Account {
            digits: 10,
            ..account
        };
        assert_eq!(account.code(59).unwrap().0, "1094287082");
        for invalid in [
            Account {
                digits: 11,
                ..account.clone()
            },
            Account {
                period: 0,
                ..account.clone()
            },
            Account {
                counter: -1,
                ..account.clone()
            },
            Account {
                secret: String::new(),
                ..account.clone()
            },
        ] {
            assert!(invalid.code(59).is_err());
        }
    }

    #[test]
    fn test_parse_otpauth_uri() {
        let account = parse_otpauth_uri(
            "otpauth://totp/ACME%20Co:john.doe@email.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=ACME+Co&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        assert_eq!(account.otp_type, OtpType::Totp);
        assert_eq!(account.service, "ACME Co");
        assert_eq!(account.account, "john.doe@email.com");
        assert_eq!(account.secret, "HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ");
        assert_eq!(account.algorithm, OtpAlgorithm::Sha256);
        assert_eq!(account.digits, 8);
        assert_eq!(account.period, 60);

        let account =
            parse_otpauth_uri("otpauth://hotp/Example?secret=JBSWY3DPEHPK3PXP&counter=7").unwrap();
        assert_eq!(account.otp_type, OtpType::Hotp);
        assert_eq!(account.service, "Example");
        assert_eq!(account.account, "");
        assert_eq!(account.counter, 7);

        let account =
            parse_otpauth_uri("otpauth://totp/Steam:gaben?secret=JBSWY3DPEHPK3PXP&encoder=steam")
                .unwrap();
        assert_eq!(account.otp_type, OtpType::Steam);
        assert_eq!(account.digits, STEAM_DIGITS);

        let account =
            parse_otpauth_uri("otpauth://totp/Steam:gaben?secret=JBSWY3DPEHPK3PXP&issuer=Steam")
                .unwrap();
        assert_eq!(account.otp_type, OtpType::Steam);
        assert_eq!(account.digits, STEAM_DIGITS);
        assert_eq!(account.account, "gaben");

        assert!(parse_otpauth_uri("https://example.com").is_err());
        assert!(parse_otpauth_uri("otpauth://totp/Example?secret=!!!").is_err());
        assert!(parse_otpauth_uri("otpauth://totp/Example").is_err());
        assert!(
            parse_otpauth_uri("otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP&digits=99").is_err()
        );
        assert!(
            parse_otpauth_uri("otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP&period=0").is_err()
        );
        assert!(parse_otpauth_uri("otpauth://yotp/Example?secret=JBSWY3DPEHPK3PXP").is_err());
    }

    #[test]
    fn test_build_otpauth_uri_roundtrip() {
        let account = Account {
            otp_type: OtpType::Hotp,
            service: "ACME Co".to_string(),
            account: "john@example.com".to_string(),
            secret: "JBSWY3DPEHPK3PXP".to_string(),
            algorithm: OtpAlgorithm::Sha512,
            digits: 8,
            counter: 42,
            ..Default::default()
        };
        let uri = build_otpauth_uri(&account);
        assert_eq!(
            uri,
            "otpauth://hotp/ACME%20Co:john%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=ACME%20Co&algorithm=SHA512&digits=8&counter=42"
        );
        let parsed = parse_otpauth_uri(&uri).unwrap();
        assert_eq!(parsed.service, account.service);
        assert_eq!(parsed.account, account.account);
        assert_eq!(parsed.algorithm, account.algorithm);
        assert_eq!(parsed.counter, 42);
    }
}

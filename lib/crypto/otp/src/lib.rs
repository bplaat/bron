/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

pub use crate::code::*;

mod code;

/// Number of characters of a Steam Guard code
pub const STEAM_DIGITS: i64 = 5;

/// Code lengths that can be generated
pub const DIGITS: std::ops::RangeInclusive<i64> = 1..=10;

// MARK: Account
/// An OTP account, as it is imported, exported and generates codes
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Kind of codes
    pub otp_type: OtpType,
    /// Service name, the issuer
    pub service: String,
    /// Account name at the service
    pub account: String,
    /// Normalized Base32 secret
    pub secret: String,
    /// HMAC hash algorithm
    pub algorithm: OtpAlgorithm,
    /// Code length
    pub digits: i64,
    /// Seconds a TOTP or Steam code is valid
    pub period: i64,
    /// Next HOTP counter value
    pub counter: i64,
    /// Icon as data URL
    pub icon: Option<String>,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            otp_type: OtpType::Totp,
            service: String::new(),
            account: String::new(),
            secret: String::new(),
            algorithm: OtpAlgorithm::Sha1,
            digits: 6,
            period: 30,
            counter: 0,
            icon: None,
        }
    }
}

// MARK: OtpType
/// Kind of OTP codes
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OtpType {
    /// Time based codes (RFC 6238)
    Totp,
    /// Counter based codes (RFC 4226)
    Hotp,
    /// Time based Steam Guard codes
    Steam,
}

impl OtpType {
    /// Lowercase name, as used in otpauth links
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::Hotp => "hotp",
            Self::Steam => "steam",
        }
    }
}

// MARK: OtpAlgorithm
/// HMAC hash algorithm of OTP codes
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OtpAlgorithm {
    /// SHA-1, the default
    Sha1,
    /// SHA-256
    Sha256,
    /// SHA-512
    Sha512,
}

impl OtpAlgorithm {
    /// Parse an algorithm name like `SHA1`, `sha-256` or `SHA512`
    pub fn parse(name: &str) -> Result<Self> {
        Ok(match name.to_ascii_lowercase().replace('-', "").as_str() {
            "sha1" => Self::Sha1,
            "sha256" => Self::Sha256,
            "sha512" => Self::Sha512,
            _ => bail!("Unsupported algorithm: {name}"),
        })
    }

    /// Lowercase name
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
        }
    }
}

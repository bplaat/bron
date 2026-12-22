/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{FromRow, FromValue};
use from_derive::{FromEnum, FromStruct};
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;
use crate::models::{User, UserRole};

// MARK: Account
#[derive(Clone, FromRow, FromStruct)]
#[from_struct(api::Account, only_into)]
pub(crate) struct Account {
    pub id: Uuid,
    pub user_id: Uuid,
    pub group_id: Option<Uuid>,
    pub otp_type: OtpType,
    pub service: String,
    pub account: String,
    pub secret: String,
    pub algorithm: OtpAlgorithm,
    pub digits: i64,
    pub period: i64,
    pub counter: i64,
    pub icon: Option<String>,
    pub position: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for Account {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            user_id: Uuid::nil(),
            group_id: None,
            otp_type: OtpType::Totp,
            service: String::new(),
            account: String::new(),
            secret: String::new(),
            algorithm: OtpAlgorithm::Sha1,
            digits: 6,
            period: 30,
            counter: 0,
            icon: None,
            position: 0,
            created_at: now,
            updated_at: now,
        }
    }
}

impl Account {
    /// The OTP fields of the account, to generate codes and export it
    pub(crate) fn to_otp(&self) -> otp::Account {
        otp::Account {
            otp_type: self.otp_type.into(),
            service: self.service.clone(),
            account: self.account.clone(),
            secret: self.secret.clone(),
            algorithm: self.algorithm.into(),
            digits: self.digits,
            period: self.period,
            counter: self.counter,
            icon: self.icon.clone(),
        }
    }
}

impl From<otp::Account> for Account {
    fn from(account: otp::Account) -> Self {
        Self {
            otp_type: account.otp_type.into(),
            service: account.service,
            account: account.account,
            secret: account.secret,
            algorithm: account.algorithm.into(),
            digits: account.digits,
            period: account.period,
            counter: account.counter,
            icon: account.icon,
            ..Default::default()
        }
    }
}

// MARK: OtpType
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::OtpType)]
#[from_enum(otp::OtpType)]
pub(crate) enum OtpType {
    Totp = 0,
    Hotp = 1,
    Steam = 2,
}

// MARK: OtpAlgorithm
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::OtpAlgorithm)]
#[from_enum(otp::OtpAlgorithm)]
pub(crate) enum OtpAlgorithm {
    Sha1 = 0,
    Sha256 = 1,
    Sha512 = 2,
}

// MARK: Validators
pub(crate) mod validators {
    use otp::base32_decode;

    pub(crate) fn is_base32(value: &str) -> validate::Result {
        match base32_decode(value) {
            Some(bytes) if !bytes.is_empty() => Ok(()),
            _ => Err(validate::Error::new("Must be a valid Base32 secret")),
        }
    }

    pub(crate) fn is_icon_data_url(value: &str) -> validate::Result {
        if plaat2fa_shared::is_icon_data_url(value) {
            Ok(())
        } else {
            Err(validate::Error::new(
                "Must be a PNG or JPEG image data URL of at most 128 KiB",
            ))
        }
    }
}

// MARK: Policies
pub(crate) mod policies {
    use super::*;

    pub(crate) fn can_access(auth_user: &User, account: &Account) -> bool {
        match auth_user.role {
            UserRole::Admin => true,
            UserRole::Normal => auth_user.id == account.user_id,
        }
    }
}

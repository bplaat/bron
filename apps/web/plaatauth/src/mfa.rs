/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use bsql::Connection;
use jiff::Timestamp;
use otp::OtpAlgorithm;
use uuid::Uuid;

use crate::consts::{
    MFA_LOGIN_EXPIRY_SECONDS, MFA_LOGIN_MAX_ATTEMPTS, RECOVERY_CODE_COUNT, TOTP_DIGITS,
    TOTP_PERIOD, TOTP_SKEW_STEPS,
};
use crate::crypto::{ct_eq, hash_token, random_token};

// MARK: Pending logins
/// Password logins that wait for their second factor
#[derive(Default)]
pub(crate) struct MfaLogins(Mutex<HashMap<String, MfaLogin>>);

struct MfaLogin {
    user_id: Uuid,
    attempts: u32,
    created_at: Instant,
}

impl MfaLogin {
    fn is_expired(&self) -> bool {
        self.created_at.elapsed() >= Duration::from_secs(MFA_LOGIN_EXPIRY_SECONDS)
    }
}

impl MfaLogins {
    /// Start a pending login for the user, returns the token that finishes it
    pub(crate) fn insert(&self, user_id: Uuid) -> String {
        let token = random_token();
        let mut logins = self.0.lock().unwrap_or_else(|p| p.into_inner());
        logins.retain(|_, login| !login.is_expired());
        logins.insert(
            token.clone(),
            MfaLogin {
                user_id,
                attempts: 0,
                created_at: Instant::now(),
            },
        );
        token
    }

    /// The user of a pending login, counting this as an attempt. A login is dropped once it
    /// expires or has used all its attempts.
    pub(crate) fn attempt(&self, token: &str) -> Option<Uuid> {
        let mut logins = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let login = logins.get_mut(token)?;
        login.attempts += 1;
        if login.is_expired() || login.attempts > MFA_LOGIN_MAX_ATTEMPTS {
            logins.remove(token);
            return None;
        }
        Some(login.user_id)
    }

    /// Finish a pending login so its token can't be used again
    pub(crate) fn remove(&self, token: &str) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(token);
    }
}

// MARK: Pending TOTP setups
/// TOTP secrets that are shown to a user but not yet confirmed with a code
#[derive(Default)]
pub(crate) struct TotpSetups(Mutex<HashMap<Uuid, (String, Instant)>>);

impl TotpSetups {
    pub(crate) fn insert(&self, user_id: Uuid, secret: String) {
        let mut setups = self.0.lock().unwrap_or_else(|p| p.into_inner());
        setups.retain(|_, (_, created_at)| {
            created_at.elapsed() < Duration::from_secs(MFA_LOGIN_EXPIRY_SECONDS * 2)
        });
        setups.insert(user_id, (secret, Instant::now()));
    }

    pub(crate) fn get(&self, user_id: Uuid) -> Option<String> {
        let setups = self.0.lock().unwrap_or_else(|p| p.into_inner());
        setups
            .get(&user_id)
            .filter(|(_, created_at)| {
                created_at.elapsed() < Duration::from_secs(MFA_LOGIN_EXPIRY_SECONDS * 2)
            })
            .map(|(secret, _)| secret.clone())
    }

    pub(crate) fn remove(&self, user_id: Uuid) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&user_id);
    }
}

// MARK: TOTP
/// A new random TOTP secret (160 bits, base32)
pub(crate) fn new_totp_secret() -> String {
    let mut secret = [0u8; 20];
    getrandom::fill(&mut secret).expect("Can't get random bytes");
    otp::base32_encode(&secret)
}

/// The otpauth URI of a TOTP secret for authenticator apps
pub(crate) fn totp_uri(issuer: &str, account: &str, secret: &str) -> String {
    otp::build_otpauth_uri(&otp::Account {
        otp_type: otp::OtpType::Totp,
        service: issuer.to_string(),
        account: account.to_string(),
        secret: secret.to_string(),
        algorithm: OtpAlgorithm::Sha1,
        digits: TOTP_DIGITS as i64,
        period: TOTP_PERIOD as i64,
        counter: 0,
        icon: None,
    })
}

/// Check a TOTP code at the given time, returns the time step it matched. Codes of the last used
/// step and before are rejected, so every code works once.
pub(crate) fn verify_totp(
    secret: &str,
    code: &str,
    last_step: Option<i64>,
    unix_seconds: u64,
) -> Option<i64> {
    let secret = otp::base32_decode(secret)?;
    let code = code.trim();
    if code.len() != TOTP_DIGITS as usize || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let now_step = unix_seconds / TOTP_PERIOD;
    let mut matched = None;
    // Check every step so the timing doesn't tell which step matched
    for step in now_step.saturating_sub(TOTP_SKEW_STEPS)..=now_step + TOTP_SKEW_STEPS {
        let expected = otp::hotp(&secret, step, OtpAlgorithm::Sha1, TOTP_DIGITS, false);
        if ct_eq(&expected, code) && last_step.is_none_or(|last| step as i64 > last) {
            matched = Some(step as i64);
        }
    }
    matched
}

// MARK: Recovery codes
fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

/// Replace the recovery codes of a user, returns the new codes to show once
pub(crate) fn replace_recovery_codes(db: &Connection, user_id: Uuid) -> Result<Vec<String>> {
    let codes = (0..RECOVERY_CODE_COUNT)
        .map(|_| {
            let mut bytes = [0u8; 10];
            getrandom::fill(&mut bytes).expect("Can't get random bytes");
            let code = otp::base32_encode(&bytes).to_lowercase();
            format!("{}-{}", &code[..8], &code[8..16])
        })
        .collect::<Vec<_>>();
    db.transaction(|db| -> Result<()> {
        db.execute("DELETE FROM recovery_codes WHERE user_id = ?", user_id)?;
        for code in &codes {
            db.execute(
                "INSERT INTO recovery_codes (id, user_id, code_hash, created_at) VALUES (?, ?, ?, ?)",
                (
                    Uuid::now_v7(),
                    user_id,
                    hash_token(&normalize_recovery_code(code)),
                    Timestamp::now(),
                ),
            )?;
        }
        Ok(())
    })?;
    Ok(codes)
}

/// Use a recovery code of a user, returns whether it was valid. Each code works once.
pub(crate) fn use_recovery_code(db: &Connection, user_id: Uuid, code: &str) -> Result<bool> {
    let result = db.execute(
        "DELETE FROM recovery_codes WHERE user_id = ? AND code_hash = ?",
        (user_id, hash_token(&normalize_recovery_code(code))),
    )?;
    Ok(result.affected_rows > 0)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "JBSWY3DPEHPK3PXP";

    fn code_at(seconds: u64) -> String {
        let secret = otp::base32_decode(SECRET).unwrap();
        otp::hotp(
            &secret,
            seconds / TOTP_PERIOD,
            OtpAlgorithm::Sha1,
            TOTP_DIGITS,
            false,
        )
    }

    #[test]
    fn test_verify_totp() {
        let now = 1_800_000_000;
        let step = (now / TOTP_PERIOD) as i64;
        assert_eq!(verify_totp(SECRET, &code_at(now), None, now), Some(step));
        // One step of clock skew both ways
        assert_eq!(
            verify_totp(SECRET, &code_at(now - 30), None, now),
            Some(step - 1)
        );
        assert_eq!(
            verify_totp(SECRET, &code_at(now + 30), None, now),
            Some(step + 1)
        );
        assert_eq!(verify_totp(SECRET, &code_at(now - 90), None, now), None);
        // A used step can't be used again
        assert_eq!(verify_totp(SECRET, &code_at(now), Some(step), now), None);
        assert_eq!(verify_totp(SECRET, "abcdef", None, now), None);
        assert_eq!(verify_totp(SECRET, "", None, now), None);
    }

    #[test]
    fn test_mfa_logins_attempts() {
        let logins = MfaLogins::default();
        let user_id = Uuid::now_v7();
        let token = logins.insert(user_id);
        for _ in 0..MFA_LOGIN_MAX_ATTEMPTS {
            assert_eq!(logins.attempt(&token), Some(user_id));
        }
        assert_eq!(logins.attempt(&token), None);
        assert_eq!(logins.attempt(&token), None);
        assert_eq!(logins.attempt("unknown"), None);
    }

    #[test]
    fn test_recovery_codes() {
        let db = Connection::open_sqlite_memory().unwrap();
        db.execute_script("PRAGMA foreign_keys = OFF").unwrap();
        bsql::run_migrations!(db, "src/migrations").unwrap();
        let user_id = Uuid::now_v7();
        let codes = replace_recovery_codes(&db, user_id).unwrap();
        assert_eq!(codes.len(), RECOVERY_CODE_COUNT);
        assert!(use_recovery_code(&db, user_id, &codes[0].to_uppercase()).unwrap());
        assert!(!use_recovery_code(&db, user_id, &codes[0]).unwrap());
        assert!(!use_recovery_code(&db, Uuid::now_v7(), &codes[1]).unwrap());
        assert!(use_recovery_code(&db, user_id, &codes[1]).unwrap());
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Length of random tokens (sessions, codes, access and refresh tokens) in bytes (256 bits)
pub(crate) const TOKEN_LENGTH: usize = 32;

// Browser session expiry in seconds (30 days), after that the user signs in again
pub(crate) const SESSION_EXPIRY_SECONDS: u64 = 30 * 24 * 60 * 60;

// PBKDF2 iterations: full strength in production, minimal in tests for speed
pub(crate) const PBKDF2_ITERATIONS: u32 = cfg_select! {
    not(test) => pbkdf2::DEFAULT_SAFE_ITERATIONS,
    _ => 1,
};

// Stored password hash of users without a password, never matches a password
pub(crate) const UNUSABLE_PASSWORD_HASH: &str = "!";

// Login rate limiting: max attempts per IP address or account per window
pub(crate) const LOGIN_RATE_LIMIT_MAX_ATTEMPTS: u32 = 10;

// Login rate limiting: window duration in seconds (15 minutes)
pub(crate) const LOGIN_RATE_LIMIT_WINDOW_SECONDS: u64 = 15 * 60;

// Seconds a password login waits for its second factor (5 minutes)
pub(crate) const MFA_LOGIN_EXPIRY_SECONDS: u64 = 5 * 60;

// Wrong second factor codes before a pending login is dropped
pub(crate) const MFA_LOGIN_MAX_ATTEMPTS: u32 = 5;

// TOTP: period in seconds, digits and accepted time steps before and after now
pub(crate) const TOTP_PERIOD: u64 = 30;
pub(crate) const TOTP_DIGITS: u32 = 6;
pub(crate) const TOTP_SKEW_STEPS: u64 = 1;

// Number of one-time recovery codes a user gets
pub(crate) const RECOVERY_CODE_COUNT: usize = 10;

// Seconds an authorization code is valid (1 minute)
pub(crate) const AUTH_CODE_EXPIRY_SECONDS: u64 = 60;

// Seconds an access token and ID token are valid (1 hour)
pub(crate) const ACCESS_TOKEN_EXPIRY_SECONDS: u64 = 60 * 60;

// Seconds a refresh token is valid (30 days)
pub(crate) const REFRESH_TOKEN_EXPIRY_SECONDS: u64 = 30 * 24 * 60 * 60;

// Seconds a forward auth session cookie is valid (1 day)
pub(crate) const PROXY_SESSION_EXPIRY_SECONDS: u64 = 24 * 60 * 60;

// Seconds a forward auth login may take before its state cookie expires (10 minutes)
pub(crate) const PROXY_STATE_EXPIRY_SECONDS: u64 = 10 * 60;

// Path on a forward auth protected host that finishes a login
pub(crate) const PROXY_CALLBACK_PATH: &str = "/.plaatauth/callback";

// Path on a forward auth protected host that ends its forward auth session
pub(crate) const PROXY_LOGOUT_PATH: &str = "/.plaatauth/logout";

// Seconds an email verification link is valid (1 day)
pub(crate) const EMAIL_VERIFICATION_EXPIRY_SECONDS: u64 = 24 * 60 * 60;

// Seconds before another verification mail can be sent to a user (1 minute)
pub(crate) const EMAIL_VERIFICATION_RESEND_SECONDS: i64 = 60;

// Max size of an uploaded app icon in bytes
pub(crate) const MAX_ICON_SIZE: usize = 256 * 1024;

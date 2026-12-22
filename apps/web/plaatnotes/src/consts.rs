/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(dead_code)]

// Length of the session token in bytes (2048 bits)
pub(crate) const SESSION_TOKEN_LENGTH: usize = 256;

// Default session expiry duration in seconds (3 months)
pub(crate) const SESSION_EXPIRY_SECONDS: u64 = 90 * 24 * 60 * 60;

// Refresh threshold: extend expiry when less than 30 days remain
pub(crate) const SESSION_REFRESH_THRESHOLD_SECONDS: u64 = 30 * 24 * 60 * 60;

// Task runner interval in seconds (1 hour)
pub(crate) const TASK_RUNNER_INTERVAL_SECONDS: u64 = 60 * 60;

// Most bytes of a note title
pub(crate) const NOTE_TITLE_MAX_LENGTH: usize = 1024;

// Most bytes of a note body (128 KiB)
pub(crate) const NOTE_BODY_MAX_LENGTH: usize = 128 * 1024;

// Number of days after which trashed notes are permanently deleted
pub(crate) const TRASHED_NOTE_EXPIRY_DAYS: i64 = 30;

// PBKDF2 iterations: full strength in production, minimal in tests for speed
pub(crate) const PBKDF2_ITERATIONS: u32 = cfg_select! {
    not(test) => pbkdf2::DEFAULT_SAFE_ITERATIONS,
    _ => 1,
};

// Login rate limiting: max attempts per window
pub(crate) const LOGIN_RATE_LIMIT_MAX_ATTEMPTS: u32 = 10;

// Login rate limiting: window duration in seconds (15 minutes)
pub(crate) const LOGIN_RATE_LIMIT_WINDOW_SECONDS: u64 = 15 * 60;

// Stored password hash of accounts without a password (OIDC only), never matches a password
pub(crate) const UNUSABLE_PASSWORD_HASH: &str = "!";

// OIDC login: seconds a started login stays valid (10 minutes)
pub(crate) const OIDC_LOGIN_EXPIRY_SECONDS: u64 = 10 * 60;

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::LazyLock;

// PBKDF2 iterations: full strength in production, minimal in tests for speed
const PBKDF2_ITERATIONS: u32 = cfg_select! {
    not(test) => pbkdf2::DEFAULT_SAFE_ITERATIONS,
    _ => 1,
};

// Stored password hash of users without a password (OIDC only), never matches a password
pub(crate) const UNUSABLE_PASSWORD_HASH: &str = "!";

static DUMMY_PASSWORD_HASH: LazyLock<String> =
    LazyLock::new(|| password_hash("invalid account password"));

/// Hash a password to store it
pub fn password_hash(password: &str) -> String {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("Can't get random bytes");
    pbkdf2::password_hash_customized(password, &salt, PBKDF2_ITERATIONS)
}

/// Verify a password, a missing or unusable hash never matches but takes the same time
pub(crate) fn password_verify(password: &str, hash: Option<&str>) -> bool {
    match hash.filter(|hash| *hash != UNUSABLE_PASSWORD_HASH) {
        Some(hash) => pbkdf2::password_verify(password, hash).unwrap_or(false),
        None => {
            _ = pbkdf2::password_verify(password, &DUMMY_PASSWORD_HASH);
            false
        }
    }
}

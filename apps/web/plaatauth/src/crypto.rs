/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use small_web_framework::auth::{
    code_challenge, ct_eq, hash_token, is_code_challenge, is_code_verifier, random_token,
};

use crate::consts::PBKDF2_ITERATIONS;

pub(crate) fn password_hash(password: &str) -> String {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("Can't get random bytes");
    pbkdf2::password_hash_customized(password, &salt, PBKDF2_ITERATIONS)
}

/// Verify a password, hashes that can't be decoded (like the unusable hash) never match
pub(crate) fn password_verify(password: &str, hash: &str) -> bool {
    pbkdf2::password_verify(password, hash).unwrap_or(false)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_password_verify() {
        let hash = password_hash("password123");
        assert!(password_verify("password123", &hash));
        assert!(!password_verify("password124", &hash));
        assert!(!password_verify(
            "password123",
            crate::consts::UNUSABLE_PASSWORD_HASH
        ));
    }
}

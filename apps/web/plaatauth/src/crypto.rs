/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use base64::prelude::*;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::consts::{PBKDF2_ITERATIONS, TOKEN_LENGTH};

/// A new random token, base64url encoded without padding
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; TOKEN_LENGTH];
    getrandom::fill(&mut bytes).expect("Can't get random bytes");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

/// The stored form of a token: its SHA-256 hash, so a database leak gives no usable tokens
pub(crate) fn hash_token(token: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

/// Compare two secrets in constant time
pub(crate) fn ct_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// The S256 code challenge of a PKCE code verifier
pub(crate) fn code_challenge(code_verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()))
}

/// Whether the value is a S256 code challenge: a base64url SHA-256 hash without padding
pub(crate) fn is_code_challenge(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Whether the value is a PKCE code verifier (RFC 7636 4.1)
pub(crate) fn is_code_verifier(value: &str) -> bool {
    (43..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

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
mod test {
    use super::*;

    #[test]
    fn test_random_token_is_unique_and_hashed() {
        let token = random_token();
        assert_eq!(token.len(), 43);
        assert_ne!(token, random_token());
        assert_eq!(hash_token(&token), hash_token(&token));
        assert_ne!(hash_token(&token), token);
    }

    #[test]
    fn test_code_challenge_rfc7636_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert!(is_code_verifier(verifier));
        let challenge = code_challenge(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(is_code_challenge(&challenge));
        assert!(!is_code_challenge("plain"));
        assert!(!is_code_verifier("too-short"));
    }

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

    #[test]
    fn test_ct_eq() {
        assert!(ct_eq("secret", "secret"));
        assert!(!ct_eq("secret", "secreT"));
        assert!(!ct_eq("secret", "secret2"));
    }
}

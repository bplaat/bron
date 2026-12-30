/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use base64::prelude::*;
use sha2::Sha256;
use subtle::ConstantTimeEq;

// Length of random tokens in bytes (256 bits)
const TOKEN_LENGTH: usize = 32;

/// A new random token, base64url encoded without padding
pub fn random_token() -> String {
    let mut bytes = [0u8; TOKEN_LENGTH];
    getrandom::fill(&mut bytes).expect("Can't get random bytes");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

/// The stored form of a token: its SHA-256 hash, so a database leak gives no usable tokens
pub fn hash_token(token: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

/// Compare two secrets in constant time
pub fn ct_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// The S256 code challenge of a PKCE code verifier
pub fn code_challenge(code_verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()))
}

/// Whether the value is a S256 code challenge: a base64url SHA-256 hash without padding
pub fn is_code_challenge(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Whether the value is a PKCE code verifier (RFC 7636 4.1)
pub fn is_code_verifier(value: &str) -> bool {
    (43..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

// MARK: Tests
#[cfg(test)]
mod tests {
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
    fn test_ct_eq() {
        assert!(ct_eq("secret", "secret"));
        assert!(!ct_eq("secret", "secreT"));
        assert!(!ct_eq("secret", "secret2"));
    }
}

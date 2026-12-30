/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! RS256 signing keys for ID tokens and their JWKS. RS256 is the one algorithm every OIDC client
//! must support. The private keys are PKCS#8 DER blobs in the database. Rotating keeps the
//! previous key in the JWKS, so clients can still check tokens signed just before.

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use base64::prelude::*;
use bsql::Connection;
use graviola::signing::rsa::{KeySize, SigningKey as RsaSigningKey};
use jiff::Timestamp;
use serde::Serialize;
use sha2::Sha256;
use zeroize::Zeroizing;

// Room for the PKCS#8 DER of a 3072-bit RSA key and the PKCS#1 DER of its public key
const KEY_DER_BUFFER_SIZE: usize = 4096;

struct SigningKey {
    kid: String,
    key: RsaSigningKey,
    jwk: Jwk,
}

#[derive(Clone, Serialize)]
pub(crate) struct Jwk {
    kty: &'static str,
    #[serde(rename = "use")]
    use_: &'static str,
    alg: &'static str,
    kid: String,
    n: String,
    e: String,
}

#[derive(Serialize)]
pub(crate) struct Jwks {
    keys: Vec<Jwk>,
}

/// The signing keys, the first one signs and all are published
pub(crate) struct SigningKeys(Vec<SigningKey>);

impl SigningKeys {
    /// Load the keys from the database, a database without keys gets a new key
    pub(crate) fn load_or_generate(db: &Connection) -> Result<Self> {
        if db.query_some::<i64>("SELECT COUNT(id) FROM signing_keys", ())? == 0 {
            log::info!("Generating a new signing key...");
            insert_new_key(db)?;
        }
        Self::load(db)
    }

    fn load(db: &Connection) -> Result<Self> {
        let keys = db
            .query::<(String, Vec<u8>)>(
                "SELECT id, private_key FROM signing_keys ORDER BY created_at DESC, rowid DESC",
                (),
            )?
            .map(|row| -> Result<SigningKey> {
                let (kid, der) = row?;
                let der = Zeroizing::new(der);
                let key = RsaSigningKey::from_pkcs8_der(&der)
                    .map_err(|err| anyhow!("can't decode signing key {kid}: {err:?}"))?;
                let jwk = jwk_from_key(&key)?;
                ensure!(
                    jwk.kid == kid,
                    "signing key {kid} doesn't match its thumbprint"
                );
                Ok(SigningKey { kid, key, jwk })
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(!keys.is_empty(), "no signing keys");
        Ok(Self(keys))
    }

    /// Add a new signing key and drop all but the previous key, returns the new key id
    pub(crate) fn rotate(db: &Connection) -> Result<String> {
        db.transaction(|db| -> Result<String> {
            let kid = insert_new_key(db)?;
            db.execute(
                "DELETE FROM signing_keys WHERE id NOT IN (SELECT id FROM signing_keys ORDER BY created_at DESC, rowid DESC LIMIT 2)",
                (),
            )?;
            Ok(kid)
        })
    }

    /// Sign the claims as a compact RS256 JWT
    pub(crate) fn sign_jwt(&self, claims: &impl Serialize) -> Result<String> {
        let key = &self.0[0];
        let header = serde_json::json!({ "alg": "RS256", "typ": "JWT", "kid": key.kid });
        let signing_input = format!(
            "{}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?),
            BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims)?)
        );
        let mut signature = vec![0u8; key.key.modulus_len_bytes()];
        let signature = key
            .key
            .sign_pkcs1_sha256(&mut signature, signing_input.as_bytes())
            .map_err(|err| anyhow!("can't sign JWT: {err:?}"))?;
        Ok(format!(
            "{signing_input}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// Check a JWT signed by one of the keys, returns its claims. The expiry is not checked
    pub(crate) fn verify_jwt(&self, jwt: &str) -> Option<serde_json::Value> {
        let (signing_input, signature) = jwt.rsplit_once('.')?;
        let (header, claims) = signing_input.split_once('.')?;
        let header: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(header).ok()?).ok()?;
        if header["alg"] != "RS256" {
            return None;
        }
        let key = self
            .0
            .iter()
            .find(|key| header["kid"] == key.kid.as_str())?;
        let signature = BASE64_URL_SAFE_NO_PAD.decode(signature).ok()?;
        key.key
            .public_key()
            .verify_pkcs1_sha256(&signature, signing_input.as_bytes())
            .ok()?;
        serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(claims).ok()?).ok()
    }

    pub(crate) fn jwks(&self) -> Jwks {
        Jwks {
            keys: self.0.iter().map(|key| key.jwk.clone()).collect(),
        }
    }
}

fn insert_new_key(db: &Connection) -> Result<String> {
    let key = RsaSigningKey::generate(KeySize::Rsa3072)
        .map_err(|err| anyhow!("can't generate signing key: {err:?}"))?;
    insert_key(db, &key)
}

pub(crate) fn insert_key(db: &Connection, key: &RsaSigningKey) -> Result<String> {
    let mut buffer = Zeroizing::new([0u8; KEY_DER_BUFFER_SIZE]);
    let der = key
        .to_pkcs8_der(&mut buffer[..])
        .map_err(|err| anyhow!("can't encode signing key: {err:?}"))?;
    let kid = jwk_from_key(key)?.kid;
    db.execute(
        "INSERT INTO signing_keys (id, private_key, created_at) VALUES (?, ?, ?)",
        (kid.clone(), der.to_vec(), Timestamp::now()),
    )?;
    Ok(kid)
}

/// The public JWK of a key, its key id is the RFC 7638 thumbprint
fn jwk_from_key(key: &RsaSigningKey) -> Result<Jwk> {
    let mut buffer = [0u8; KEY_DER_BUFFER_SIZE];
    let der = key
        .public_key()
        .to_pkcs1_der(&mut buffer)
        .map_err(|err| anyhow!("can't encode public key: {err:?}"))?;
    let (n, e) = parse_rsa_public_key(der).context("invalid RSA public key DER")?;
    let n = BASE64_URL_SAFE_NO_PAD.encode(n);
    let e = BASE64_URL_SAFE_NO_PAD.encode(e);
    let thumbprint = format!(r#"{{"e":"{e}","kty":"RSA","n":"{n}"}}"#);
    Ok(Jwk {
        kty: "RSA",
        use_: "sig",
        alg: "RS256",
        kid: BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(thumbprint.as_bytes())),
        n,
        e,
    })
}

/// Parse a PKCS#1 RSAPublicKey (`SEQUENCE { INTEGER n, INTEGER e }`) into its unsigned big endian
/// modulus and exponent
fn parse_rsa_public_key(der: &[u8]) -> Result<(&[u8], &[u8])> {
    let (sequence, rest) = der_element(der, 0x30)?;
    ensure!(rest.is_empty(), "trailing data after sequence");
    let (n, rest) = der_element(sequence, 0x02)?;
    let (e, rest) = der_element(rest, 0x02)?;
    ensure!(rest.is_empty(), "trailing data after exponent");
    Ok((strip_sign_byte(n), strip_sign_byte(e)))
}

const fn strip_sign_byte(int: &[u8]) -> &[u8] {
    match int {
        [0, rest @ ..] if !rest.is_empty() => rest,
        _ => int,
    }
}

/// Read one DER element with the expected tag, returns its content and the bytes after it
fn der_element(input: &[u8], tag: u8) -> Result<(&[u8], &[u8])> {
    let [actual_tag, first_length, rest @ ..] = input else {
        bail!("truncated element");
    };
    ensure!(*actual_tag == tag, "unexpected tag {actual_tag:#x}");
    let (length, rest) = if first_length & 0x80 == 0 {
        (*first_length as usize, rest)
    } else {
        let count = (first_length & 0x7f) as usize;
        ensure!(
            (1..=2).contains(&count) && rest.len() >= count,
            "bad length"
        );
        let length = rest[..count]
            .iter()
            .fold(0usize, |length, byte| (length << 8) | *byte as usize);
        (length, &rest[count..])
    };
    ensure!(rest.len() >= length, "truncated content");
    Ok(rest.split_at(length))
}

// MARK: Tests
#[cfg(test)]
pub(crate) mod tests {
    use std::sync::LazyLock;

    use graviola::signing::rsa::VerifyingKey;

    use super::*;

    /// One key for all tests, as generating keys is slow
    pub(crate) static TEST_KEY_DER: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let key = RsaSigningKey::generate(KeySize::Rsa2048).unwrap();
        let mut buffer = [0u8; KEY_DER_BUFFER_SIZE];
        key.to_pkcs8_der(&mut buffer).unwrap().to_vec()
    });

    pub(crate) fn insert_test_key(db: &Connection) {
        let key = RsaSigningKey::from_pkcs8_der(&TEST_KEY_DER).unwrap();
        insert_key(db, &key).unwrap();
    }

    /// Check the signature of a JWT signed by the test key, returns its claims
    pub(crate) fn verify_test_jwt(jwt: &str) -> serde_json::Value {
        let key = RsaSigningKey::from_pkcs8_der(&TEST_KEY_DER).unwrap();
        let public: VerifyingKey = key.public_key();
        let (signing_input, signature) = jwt.rsplit_once('.').unwrap();
        let signature = BASE64_URL_SAFE_NO_PAD.decode(signature).unwrap();
        public
            .verify_pkcs1_sha256(&signature, signing_input.as_bytes())
            .expect("valid JWT signature");
        let (header, claims) = signing_input.split_once('.').unwrap();
        let header: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(header).unwrap()).unwrap();
        assert_eq!(header["alg"], "RS256");
        assert_eq!(header["kid"], jwk_from_key(&key).unwrap().kid);
        serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap()
    }

    fn test_database() -> Connection {
        let db = Connection::open_sqlite_memory().unwrap();
        bsql::run_migrations!(db, "src/migrations").unwrap();
        db
    }

    #[test]
    fn test_sign_and_jwks() {
        let db = test_database();
        insert_test_key(&db);
        let keys = SigningKeys::load_or_generate(&db).unwrap();
        let jwt = keys.sign_jwt(&serde_json::json!({ "sub": "1" })).unwrap();
        assert_eq!(verify_test_jwt(&jwt)["sub"], "1");
        assert_eq!(keys.verify_jwt(&jwt).unwrap()["sub"], "1");
        let (signing_input, _) = jwt.rsplit_once('.').unwrap();
        assert!(keys.verify_jwt(&format!("{signing_input}.AAAA")).is_none());
        assert!(keys.verify_jwt("garbage").is_none());

        let jwks = serde_json::to_value(keys.jwks()).unwrap();
        assert_eq!(jwks["keys"].as_array().unwrap().len(), 1);
        assert_eq!(jwks["keys"][0]["kty"], "RSA");
        assert_eq!(jwks["keys"][0]["e"], "AQAB");
        // 2048-bit modulus without the DER sign byte
        let n = BASE64_URL_SAFE_NO_PAD
            .decode(jwks["keys"][0]["n"].as_str().unwrap())
            .unwrap();
        assert_eq!(n.len(), 256);
    }

    #[test]
    fn test_rotate_keeps_previous_key() {
        let db = test_database();
        insert_test_key(&db);
        let first = SigningKeys::load(&db).unwrap().0[0].kid.clone();
        let second = SigningKeys::rotate(&db).unwrap();
        let third = SigningKeys::rotate(&db).unwrap();
        let keys = SigningKeys::load(&db).unwrap();
        let kids = keys.0.iter().map(|key| key.kid.clone()).collect::<Vec<_>>();
        assert_eq!(kids, vec![third, second]);
        assert!(!kids.contains(&first));
    }

    #[test]
    fn test_parse_rsa_public_key_rejects_garbage() {
        assert!(parse_rsa_public_key(&[]).is_err());
        assert!(parse_rsa_public_key(&[0x30, 0x03, 0x02, 0x01]).is_err());
        assert!(
            parse_rsa_public_key(&[0x30, 0x06, 0x02, 0x01, 0x05, 0x02, 0x01, 0x03, 0x00]).is_err()
        );
        let (n, e) =
            parse_rsa_public_key(&[0x30, 0x07, 0x02, 0x02, 0x00, 0x85, 0x02, 0x01, 0x03]).unwrap();
        assert_eq!((n, e), (&[0x85u8][..], &[0x03u8][..]));
    }
}

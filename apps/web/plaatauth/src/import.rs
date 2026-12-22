/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Import of an Authentik export made with `docs/authentik-export.py`. Password hashes, subjects,
//! TOTP secrets and client credentials are kept, so users and apps keep working unchanged.

use std::collections::HashMap;

use anyhow::{Context as _, Result, bail, ensure};
use base64::prelude::*;
use bsql::Connection;
use jiff::Timestamp;
use serde::Deserialize;
use uuid::Uuid;

use crate::consts::{TOTP_DIGITS, TOTP_PERIOD, UNUSABLE_PASSWORD_HASH};
use crate::context::DatabaseHelpers;
use crate::crypto::hash_token;
use crate::models::{App, AppKind, Group, SubjectMode, User, UserRole};

#[derive(Deserialize)]
struct Export {
    users: Vec<ExportUser>,
    groups: Vec<String>,
    apps: Vec<ExportApp>,
}

#[derive(Deserialize)]
struct ExportUser {
    username: String,
    email: String,
    name: String,
    password: String,
    uid: String,
    active: bool,
    admin: bool,
    groups: Vec<String>,
    totp: Vec<ExportTotp>,
}

#[derive(Deserialize)]
struct ExportTotp {
    key: String,
    digits: u32,
    step: u64,
    last_t: Option<i64>,
}

#[derive(Deserialize)]
struct ExportApp {
    slug: String,
    name: String,
    launch_url: Option<String>,
    category: Option<String>,
    icon: Option<String>,
    groups: Vec<String>,
    users: Vec<String>,
    kind: String,
    host: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    sub_mode: Option<String>,
}

/// Convert a Django `pbkdf2_sha256$iterations$salt$hash` hash to the PlaatAuth format, other
/// hashes become unusable so those users need a new password
pub(crate) fn convert_django_hash(hash: &str) -> Option<String> {
    let ["pbkdf2_sha256", iterations, salt, hash] = hash.split('$').collect::<Vec<_>>()[..] else {
        return None;
    };
    let iterations = iterations.parse::<u32>().ok()?;
    let hash = BASE64_STANDARD.decode(hash).ok()?;
    let converted = format!(
        "$pbkdf2-sha256$t={iterations}${}${}",
        BASE64_STANDARD_NO_PAD.encode(salt.as_bytes()),
        BASE64_STANDARD_NO_PAD.encode(hash)
    );
    // Only hashes the verifier accepts are kept
    pbkdf2::password_verify("", &converted).ok()?;
    Some(converted)
}

/// Convert a hex TOTP key of django-otp to base32
fn convert_totp_key(key: &str) -> Option<String> {
    let bytes = (0..key.len())
        .step_by(2)
        .map(|i| {
            key.get(i..i + 2)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        })
        .collect::<Option<Vec<_>>>()?;
    (!bytes.is_empty()).then(|| otp::base32_encode(&bytes))
}

pub(crate) fn run(path: &str, db: &Connection) -> Result<String> {
    let export: Export =
        serde_json::from_slice(&std::fs::read(path).with_context(|| format!("can't read {path}"))?)
            .context("invalid Authentik export")?;
    ensure!(
        db.query_some::<i64>("SELECT COUNT(id) FROM users", ())? == 0
            && db.query_some::<i64>("SELECT COUNT(id) FROM apps", ())? == 0,
        "the database must be empty, import into a new DATA_PATH"
    );

    db.transaction(|db| -> Result<String> {
        let mut group_ids = HashMap::new();
        for name in &export.groups {
            let group = Group {
                name: name.clone(),
                ..Default::default()
            };
            db.execute(
                format!(
                    "INSERT INTO groups ({}) VALUES ({})",
                    Group::columns(),
                    Group::values()
                ),
                group.clone(),
            )?;
            group_ids.insert(name.clone(), group.id);
        }

        let mut user_ids = HashMap::new();
        for export_user in &export.users {
            let password = convert_django_hash(&export_user.password).unwrap_or_else(|| {
                if !export_user.password.is_empty() && !export_user.password.starts_with('!') {
                    log::warn!(
                        "Password hash of {} is not supported, it needs a new password",
                        export_user.username
                    );
                }
                UNUSABLE_PASSWORD_HASH.to_string()
            });
            let totp = export_user
                .totp
                .iter()
                .find(|totp| totp.digits == TOTP_DIGITS && totp.step == TOTP_PERIOD);
            if export_user.totp.len() > usize::from(totp.is_some()) {
                log::warn!(
                    "Only one 6 digit 30 second TOTP device of {} is imported",
                    export_user.username
                );
            }
            let user = User {
                username: export_user.username.clone(),
                email: export_user.email.clone(),
                name: if export_user.name.is_empty() {
                    export_user.username.clone()
                } else {
                    export_user.name.clone()
                },
                password,
                subject: export_user.uid.clone(),
                // Apps got a verified email from Authentik, keep it so their account links hold
                email_verified_at: Some(Timestamp::now()),
                role: if export_user.admin {
                    UserRole::Admin
                } else {
                    UserRole::Normal
                },
                active: export_user.active,
                totp_secret: totp
                    .map(|totp| convert_totp_key(&totp.key).context("invalid TOTP key"))
                    .transpose()?,
                totp_last_step: totp.and_then(|totp| totp.last_t),
                ..Default::default()
            };
            db.insert_user(&user)?;
            for group in &export_user.groups {
                if let Some(group_id) = group_ids.get(group) {
                    db.execute(
                        "INSERT INTO group_users (group_id, user_id) VALUES (?, ?)",
                        (*group_id, user.id),
                    )?;
                }
            }
            user_ids.insert(export_user.username.clone(), user.id);
        }

        for export_app in &export.apps {
            let (kind, subject_mode) = match export_app.kind.as_str() {
                "oidc" => (
                    AppKind::Oidc,
                    match export_app.sub_mode.as_deref() {
                        Some("hashed_user_id") => SubjectMode::UserId,
                        Some("user_username") => SubjectMode::Username,
                        mode => bail!(
                            "app {} has an unsupported sub mode: {mode:?}",
                            export_app.slug
                        ),
                    },
                ),
                "forward_auth" => (AppKind::ForwardAuth, SubjectMode::UserId),
                kind => bail!("app {} has an unknown kind: {kind}", export_app.slug),
            };
            // Callback URIs of the Authentik proxy outpost are not needed for forward auth
            let redirect_uris = if kind == AppKind::Oidc {
                export_app.redirect_uris.join("\n")
            } else {
                String::new()
            };
            let app = App {
                slug: export_app.slug.clone(),
                name: export_app.name.clone(),
                kind,
                launch_url: export_app.launch_url.clone(),
                category: export_app.category.clone(),
                client_id: (kind == AppKind::Oidc)
                    .then(|| export_app.client_id.clone())
                    .flatten(),
                client_secret_hash: export_app
                    .client_secret
                    .as_deref()
                    .filter(|_| kind == AppKind::Oidc)
                    .map(hash_token),
                redirect_uris,
                subject_mode,
                host: export_app
                    .host
                    .clone()
                    .filter(|_| kind == AppKind::ForwardAuth),
                ..Default::default()
            };
            db.execute(
                format!(
                    "INSERT INTO apps ({}) VALUES ({})",
                    App::columns(),
                    App::values()
                ),
                app.clone(),
            )?;
            if let Some(icon) = &export_app.icon {
                db.execute(
                    "UPDATE apps SET icon = ? WHERE id = ?",
                    (BASE64_STANDARD.decode(icon)?, app.id),
                )?;
            }
            for group in &export_app.groups {
                let group_id = group_ids.get(group).with_context(|| {
                    format!("app {} is bound to unknown group {group}", app.slug)
                })?;
                db.execute(
                    "INSERT INTO app_bindings (app_id, group_id) VALUES (?, ?)",
                    (app.id, *group_id),
                )?;
            }
            // Authentik opens apps without bindings to everyone, here they need a binding
            let usernames = if export_app.groups.is_empty() && export_app.users.is_empty() {
                user_ids.keys().cloned().collect()
            } else {
                export_app.users.clone()
            };
            for username in &usernames {
                let user_id: Uuid = *user_ids.get(username).with_context(|| {
                    format!("app {} is bound to unknown user {username}", app.slug)
                })?;
                db.execute(
                    "INSERT INTO app_bindings (app_id, user_id) VALUES (?, ?)",
                    (app.id, user_id),
                )?;
            }
        }
        Ok(format!(
            "Imported {} users, {} groups and {} apps",
            export.users.len(),
            export.groups.len(),
            export.apps.len()
        ))
    })
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::context::Context;
    use crate::crypto::password_verify;

    #[test]
    fn test_convert_django_hash() {
        // Django's own test vector: the Django format with 1 iteration
        let hash = pbkdf2::pbkdf2_hmac_sha256(b"password", b"seasalt1", 1, 32);
        let django = format!("pbkdf2_sha256$1$seasalt1${}", BASE64_STANDARD.encode(hash));
        let converted = convert_django_hash(&django).unwrap();
        assert!(password_verify("password", &converted));
        assert!(!password_verify("wrong", &converted));
        assert_eq!(convert_django_hash("!unusable"), None);
        assert_eq!(
            convert_django_hash("argon2$argon2id$v=19$m=1,t=1,p=1$x$y"),
            None
        );
    }

    #[test]
    fn test_convert_totp_key() {
        assert_eq!(
            convert_totp_key("48656c6c6f21deadbeef").as_deref(),
            Some("JBSWY3DPEHPK3PXP")
        );
        assert_eq!(convert_totp_key("zz"), None);
        assert_eq!(convert_totp_key(""), None);
    }

    #[test]
    fn test_import() {
        let ctx = Context::with_test_database().unwrap();
        let hash = pbkdf2::pbkdf2_hmac_sha256(b"secret", b"salt1234", 2, 32);
        let export = serde_json::json!({
            "users": [
                { "username": "bplaat", "email": "b@example.com", "name": "B", "password": format!("pbkdf2_sha256$2$salt1234${}", BASE64_STANDARD.encode(hash)),
                  "uid": "abc123", "active": true, "admin": true, "groups": ["admins"],
                  "totp": [{ "key": "48656c6c6f21deadbeef", "digits": 6, "step": 30, "last_t": 5 }] },
                { "username": "wplaat", "email": "w@example.com", "name": "", "password": "!", "uid": "def456",
                  "active": true, "admin": false, "groups": [], "totp": [] }
            ],
            "groups": ["admins"],
            "apps": [
                { "slug": "forgejo", "name": "Forgejo", "launch_url": "https://git.example.com", "category": "Other", "icon": null,
                  "groups": [], "users": ["bplaat"], "kind": "oidc", "client_id": "cid", "client_secret": "csecret",
                  "redirect_uris": ["https://git.example.com/cb"], "sub_mode": "user_username" },
                { "slug": "radarr", "name": "Radarr", "launch_url": null, "category": null, "icon": null,
                  "groups": ["admins"], "users": [], "kind": "forward_auth", "host": "radarr.example.com" },
                { "slug": "music", "name": "Music", "launch_url": null, "category": null, "icon": null,
                  "groups": [], "users": [], "kind": "forward_auth", "host": "music.example.com" }
            ]
        });
        let dir = std::env::temp_dir().join(format!("plaatauth-import-{}", Uuid::now_v7()));
        std::fs::write(&dir, export.to_string()).unwrap();
        let result = run(dir.to_str().unwrap(), &ctx.database);
        std::fs::remove_file(&dir).unwrap();
        assert_eq!(result.unwrap(), "Imported 2 users, 1 groups and 3 apps");

        let (password, subject, totp_secret, role) = ctx
            .database
            .query_some::<(String, String, Option<String>, UserRole)>(
                "SELECT password, subject, totp_secret, role FROM users WHERE username = 'bplaat'",
                (),
            )
            .unwrap();
        assert!(password_verify("secret", &password));
        assert_eq!(subject, "abc123");
        assert_eq!(totp_secret.as_deref(), Some("JBSWY3DPEHPK3PXP"));
        assert_eq!(role, UserRole::Admin);
        let secret_hash = ctx
            .database
            .query_some::<String>(
                "SELECT client_secret_hash FROM apps WHERE slug = 'forgejo'",
                (),
            )
            .unwrap();
        assert_eq!(secret_hash, hash_token("csecret"));

        // Apps that were open to everyone are bound to all imported users
        let music_bindings = ctx
            .database
            .query_some::<i64>(
                "SELECT COUNT(*) FROM app_bindings WHERE app_id = (SELECT id FROM apps WHERE slug = 'music')",
                (),
            )
            .unwrap();
        assert_eq!(music_bindings, 2);

        // A second import is refused
        std::fs::write(&dir, export.to_string()).unwrap();
        assert!(run(dir.to_str().unwrap(), &ctx.database).is_err());
        std::fs::remove_file(&dir).unwrap();
    }
}

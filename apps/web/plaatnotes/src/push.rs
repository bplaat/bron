/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Push notifications with Firebase Cloud Messaging, on when `FIREBASE_CREDENTIALS` is set to the
//! service account JSON of the Firebase project, or to the path of that file

use std::env;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use graviola::signing::rsa::SigningKey;
use jiff::Timestamp;
use log::{error, warn};
use serde::Deserialize;
use serde_json::json;
use small_http::{Request, Status};

const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

// MARK: Push
/// The sender of push notifications, does nothing without Firebase credentials
#[derive(Clone, Default)]
pub(crate) struct Push(Option<Arc<Firebase>>);

/// A notification to the devices of a user
pub(crate) struct PushMessage {
    pub title: String,
    pub body: String,
    /// The id of the notification, a newer one with the same tag replaces it
    pub tag: String,
    /// The Android notification channel
    pub channel_id: &'static str,
    /// The page the web notification opens, Firebase only accepts HTTPS links
    pub link: Option<String>,
    pub data: Vec<(&'static str, String)>,
}

impl Push {
    /// The sender of the Firebase project of `FIREBASE_CREDENTIALS`
    pub(crate) fn from_env() -> Result<Self> {
        let Some(credentials) = env::var("FIREBASE_CREDENTIALS")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        else {
            return Ok(Self(None));
        };
        let json = if credentials.starts_with('{') {
            credentials
        } else {
            std::fs::read_to_string(&credentials)
                .with_context(|| format!("Can't read FIREBASE_CREDENTIALS file {credentials}"))?
        };
        // The error of a broken file can contain the private key, so it is left out
        let account = serde_json::from_str::<ServiceAccount>(&json)
            .map_err(|_| anyhow!("FIREBASE_CREDENTIALS is not a service account JSON"))?;
        Ok(Self(Some(Arc::new(Firebase::new(account)?))))
    }

    /// Whether push notifications are sent
    pub(crate) const fn is_enabled(&self) -> bool {
        self.0.is_some()
    }

    /// Send the message to every push token in the background, `on_stale` gets the tokens that
    /// Firebase no longer knows
    pub(crate) fn send(
        &self,
        message: PushMessage,
        tokens: Vec<String>,
        on_stale: impl FnOnce(Vec<String>) + Send + 'static,
    ) {
        let Some(firebase) = self.0.clone() else {
            return;
        };
        if tokens.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let stale = tokens
                .into_iter()
                .filter(|token| match firebase.send(&message, token) {
                    Ok(delivered) => !delivered,
                    Err(err) => {
                        error!("Can't send push notification: {err}");
                        false
                    }
                })
                .collect::<Vec<_>>();
            if !stale.is_empty() {
                on_stale(stale);
            }
        });
    }
}

// MARK: Firebase
#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    token_uri: String,
}

struct Firebase {
    project_id: String,
    client_email: String,
    token_uri: String,
    key: SigningKey,
    access_token: Mutex<Option<(String, Timestamp)>>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct FcmErrorResponse {
    error: FcmError,
}

#[derive(Deserialize)]
struct FcmError {
    #[serde(default)]
    details: Vec<FcmErrorDetail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FcmErrorDetail {
    #[serde(default)]
    error_code: String,
}

impl Firebase {
    fn new(account: ServiceAccount) -> Result<Self> {
        let der = BASE64_STANDARD
            .decode(
                account
                    .private_key
                    .lines()
                    .filter(|line| !line.starts_with("-----"))
                    .collect::<String>(),
            )
            .map_err(|_| anyhow!("FIREBASE_CREDENTIALS has no valid private key"))?;
        let key = SigningKey::from_pkcs8_der(&der)
            .map_err(|_| anyhow!("FIREBASE_CREDENTIALS has no valid private key"))?;
        Ok(Self {
            project_id: account.project_id,
            client_email: account.client_email,
            token_uri: account.token_uri,
            key,
            access_token: Mutex::new(None),
        })
    }

    /// The signed JWT that the service account trades for an access token
    fn assertion(&self, now: Timestamp) -> Result<String> {
        let header = json!({ "alg": "RS256", "typ": "JWT" });
        let claims = json!({
            "iss": self.client_email,
            "scope": FCM_SCOPE,
            "aud": self.token_uri,
            "iat": now.as_second(),
            "exp": now.as_second() + 3600,
        });
        let signing_input = format!(
            "{}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?),
            BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?)
        );
        let mut signature = vec![0; self.key.modulus_len_bytes()];
        let signature = self
            .key
            .sign_pkcs1_sha256(&mut signature, signing_input.as_bytes())
            .map_err(|err| anyhow!("can't sign JWT: {err:?}"))?;
        Ok(format!(
            "{signing_input}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// An access token, a new one when the last one expires within a minute
    fn access_token(&self) -> Result<String> {
        let mut cached = self
            .access_token
            .lock()
            .map_err(|_| anyhow!("access token lock poisoned"))?;
        let now = Timestamp::now();
        if let Some((token, expires_at)) = cached.as_ref()
            && *expires_at > now + Duration::from_secs(60)
        {
            return Ok(token.clone());
        }

        let assertion = self.assertion(now)?;
        let res = Request::post(&self.token_uri)
            .header("Accept", "application/json")
            .urlencoded(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .fetch()
            .map_err(|err| anyhow!("token request failed: {err}"))?;
        ensure!(
            res.status == Status::Ok,
            "token request failed: status {}",
            res.status as u16
        );
        let token: TokenResponse = serde_json::from_slice(&res.body)?;
        *cached = Some((
            token.access_token.clone(),
            now + Duration::from_secs(token.expires_in),
        ));
        Ok(token.access_token)
    }

    /// Send a message to one push token, returns `false` when Firebase doesn't know the token
    fn send(&self, message: &PushMessage, token: &str) -> Result<bool> {
        let body = fcm_message(message, token);
        let res = Request::post(format!(
            "https://fcm.googleapis.com/v1/projects/{}/messages:send",
            self.project_id
        ))
        .bearer_auth(self.access_token()?)
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .fetch()
        .map_err(|err| anyhow!("send request failed: {err}"))?;
        if res.status == Status::Ok {
            return Ok(true);
        }

        let error_code = serde_json::from_slice::<FcmErrorResponse>(&res.body)
            .ok()
            .and_then(|res| res.error.details.into_iter().next())
            .map(|detail| detail.error_code)
            .unwrap_or_default();
        // Only an unregistered token is stale, an invalid argument can also be a broken message
        match error_code.as_str() {
            "UNREGISTERED" => Ok(false),
            "SENDER_ID_MISMATCH" => {
                bail!(
                    "the push token belongs to another Firebase project than FIREBASE_CREDENTIALS"
                )
            }
            _ => {
                warn!(
                    "Push notification delivery failed: status {} {error_code}",
                    res.status as u16
                );
                Ok(true)
            }
        }
    }
}

/// The FCM v1 message of a notification to one push token
fn fcm_message(message: &PushMessage, token: &str) -> serde_json::Value {
    let data = message
        .data
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect::<serde_json::Map<_, _>>();
    let mut webpush = json!({ "notification": { "tag": message.tag } });
    if let Some(link) = &message.link {
        webpush["fcm_options"] = json!({ "link": link });
    }
    json!({
        "message": {
            "token": token,
            "notification": { "title": message.title, "body": message.body },
            "data": data,
            "android": {
                "notification": { "tag": message.tag, "channel_id": message.channel_id },
            },
            "webpush": webpush,
        }
    })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use graviola::signing::rsa::KeySize;

    use super::*;

    #[test]
    fn test_assertion_is_signed_by_the_service_account() {
        let key = SigningKey::generate(KeySize::Rsa2048).unwrap();
        let mut der = vec![0; 4096];
        let der = key.to_pkcs8_der(&mut der).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            BASE64_STANDARD.encode(der)
        );
        let account = serde_json::from_value::<ServiceAccount>(json!({
            "type": "service_account",
            "project_id": "test",
            "client_email": "push@test.iam.gserviceaccount.com",
            "private_key": pem,
            "token_uri": "https://oauth2.googleapis.com/token",
        }))
        .unwrap();
        let firebase = Firebase::new(account).unwrap();

        let jwt = firebase
            .assertion(Timestamp::from_second(1000).unwrap())
            .unwrap();
        let (signing_input, signature) = jwt.rsplit_once('.').unwrap();
        key.public_key()
            .verify_pkcs1_sha256(
                &BASE64_URL_SAFE_NO_PAD.decode(signature).unwrap(),
                signing_input.as_bytes(),
            )
            .unwrap();
        let (_, claims) = signing_input.split_once('.').unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
        assert_eq!(claims["iss"], "push@test.iam.gserviceaccount.com");
        assert_eq!(claims["scope"], FCM_SCOPE);
        assert_eq!(claims["exp"], 4600);
    }

    #[test]
    fn test_fcm_message() {
        let message = PushMessage {
            title: "Bastiaan sent a file".to_string(),
            body: "photo.jpg".to_string(),
            tag: "drop-1".to_string(),
            channel_id: "drops",
            link: Some("https://notes.example.com/drops".to_string()),
            data: vec![("dropId", "1".to_string())],
        };
        let body = fcm_message(&message, "token");
        assert_eq!(body["message"]["token"], "token");
        assert_eq!(body["message"]["data"]["dropId"], "1");
        assert_eq!(body["message"]["android"]["notification"]["tag"], "drop-1");
        assert_eq!(
            body["message"]["webpush"]["fcm_options"]["link"],
            "https://notes.example.com/drops"
        );

        // Without an HTTPS origin there is no link, Firebase would refuse the message
        let body = fcm_message(
            &PushMessage {
                link: None,
                ..message
            },
            "token",
        );
        assert!(body["message"]["webpush"].get("fcm_options").is_none());
    }
}

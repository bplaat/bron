/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// OpenID Connect login with the Authorization Code flow, PKCE (S256) and a confidential client.
// The ID token is fetched directly from the issuer's token endpoint over verified TLS with the
// client secret, so that TLS check replaces the token signature check (OIDC Core 3.1.3.7).

use std::collections::HashMap;
use std::env;
use std::str::FromStr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use base64::prelude::*;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use small_http::{Request, Status};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::auth::consts::{OIDC_APP_LOGIN_EXPIRY_SECONDS, OIDC_LOGIN_EXPIRY_SECONDS};
use crate::auth::crypto::{code_challenge, random_token};
use crate::auth::models::user::UserRole;

// MARK: AuthConfig
/// Enabled login methods, parsed from a comma separated list like `password,oidc`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AuthMethods {
    pub password: bool,
    pub oidc: bool,
}

impl FromStr for AuthMethods {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let mut methods = Self {
            password: false,
            oidc: false,
        };
        for method in value.split(',').map(str::trim) {
            match method {
                "password" => methods.password = true,
                "oidc" => methods.oidc = true,
                _ => {
                    bail!("invalid AUTH_METHODS method: '{method}' (expected password and/or oidc)")
                }
            }
        }
        Ok(methods)
    }
}

pub(crate) struct AuthConfig {
    pub password_enabled: bool,
    pub oidc: Option<OidcClient>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            password_enabled: true,
            oidc: None,
        }
    }
}

impl AuthConfig {
    /// Whether user roles come from the OIDC provider groups.
    pub(crate) fn roles_synced(&self) -> bool {
        self.oidc
            .as_ref()
            .is_some_and(|oidc| oidc.admin_group.is_some())
    }

    pub(crate) fn from_env(
        server_origin: &str,
        login_cookie: Option<&'static str>,
    ) -> Result<Self> {
        let methods: AuthMethods = env::var("AUTH_METHODS")
            .unwrap_or_else(|_| "password".to_string())
            .parse()?;
        let oidc = if methods.oidc {
            let login_cookie = login_cookie.context("This app has no OIDC login")?;
            Some(OidcClient::from_env(server_origin, login_cookie)?)
        } else {
            None
        };
        Ok(Self {
            password_enabled: methods.password,
            oidc,
        })
    }
}

// MARK: AppLogins
/// Logins finished in the browser for native apps. The app collects its login once with the
/// code verifier of its challenge, so another app that catches the redirect to the app can't.
#[derive(Default)]
pub(crate) struct AppLogins(Mutex<HashMap<String, AppLogin>>);

struct AppLogin {
    challenge: String,
    user_id: Uuid,
    refresh_token: Option<String>,
    created_at: Instant,
}

impl AppLogin {
    fn is_expired(&self) -> bool {
        self.created_at.elapsed() >= Duration::from_secs(OIDC_APP_LOGIN_EXPIRY_SECONDS)
    }
}

impl AppLogins {
    /// Keep the login of the user for the app with the challenge, returns the code to collect it.
    pub(crate) fn insert(
        &self,
        challenge: String,
        user_id: Uuid,
        refresh_token: Option<String>,
    ) -> Result<String> {
        let code = random_token();
        let mut logins = self.0.lock().unwrap_or_else(|p| p.into_inner());
        logins.retain(|_, login| !login.is_expired());
        logins.insert(
            code.clone(),
            AppLogin {
                challenge,
                user_id,
                refresh_token,
                created_at: Instant::now(),
            },
        );
        Ok(code)
    }

    /// Collect a login once, returns the user and its refresh token when the code verifier
    /// matches its challenge.
    pub(crate) fn take(&self, code: &str, code_verifier: &str) -> Option<(Uuid, Option<String>)> {
        let login = self
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(code)?;
        (!login.is_expired() && code_challenge(code_verifier) == login.challenge)
            .then_some((login.user_id, login.refresh_token))
    }
}

// MARK: OidcClient
pub(crate) struct OidcClient {
    pub name: String,
    pub admin_group: Option<String>,
    issuer: String,
    client_id: String,
    client_secret: Zeroizing<String>,
    redirect_uri: String,
    /// Name of the cookie that holds a started login.
    login_cookie: &'static str,
    discovery: OnceLock<Discovery>,
}

/// A started login, kept in an HttpOnly cookie so only the browser that started it can finish it.
struct LoginCookie {
    state: String,
    nonce: String,
    code_verifier: Zeroizing<String>,
    created_at: i64,
    app_challenge: Option<String>,
    /// Port on this computer where a desktop app waits for the login
    app_port: Option<u16>,
}

/// A login confirmed by the provider, with the challenge of the app that started it.
pub(crate) struct FinishedLogin {
    pub identity: OidcIdentity,
    /// Refresh token to check the session with the provider, when it gave one
    pub refresh_token: Option<String>,
    pub app_challenge: Option<String>,
    pub app_port: Option<u16>,
}

/// The identity of a user as confirmed by the OIDC provider.
pub(crate) struct OidcIdentity {
    pub subject: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub first_name: String,
    pub last_name: String,
    pub groups: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
}

/// Tokens of the provider, a refresh gives no ID token and may give no new refresh token
#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    pub access_token: String,
    token_type: String,
    id_token: Option<String>,
    pub refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct OAuthError {
    error: String,
}

#[derive(Deserialize)]
struct IdTokenClaims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    nonce: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct UserInfo {
    sub: String,
    email: Option<String>,
    #[serde(default)]
    email_verified: bool,
    name: Option<String>,
    given_name: Option<String>,
    family_name: Option<String>,
    groups: Option<Vec<String>>,
}

impl OidcClient {
    fn from_env(server_origin: &str, login_cookie: &'static str) -> Result<Self> {
        if server_origin == "*" {
            bail!("SERVER_ORIGIN must be set to the public origin when OIDC login is enabled");
        }
        let issuer = required_env("OIDC_ISSUER")?;
        log::info!("OIDC login enabled with issuer {issuer}");
        Ok(Self {
            name: env::var("OIDC_NAME").unwrap_or_else(|_| "SSO".to_string()),
            admin_group: env::var("OIDC_ADMIN_GROUP")
                .ok()
                .filter(|group| !group.is_empty()),
            issuer,
            client_id: required_env("OIDC_CLIENT_ID")?,
            client_secret: Zeroizing::new(required_env("OIDC_CLIENT_SECRET")?),
            redirect_uri: format!("{}/auth/callback", server_origin.trim_end_matches('/')),
            login_cookie,
            discovery: OnceLock::new(),
        })
    }

    /// The role for the identity's groups, or `None` when roles aren't synced or the provider
    /// sent no groups, then the user keeps its role.
    pub(crate) fn synced_role(&self, identity: &OidcIdentity) -> Option<UserRole> {
        let admin_group = self.admin_group.as_ref()?;
        let Some(groups) = &identity.groups else {
            log::warn!("OIDC provider sent no groups claim, user role is not synced");
            return None;
        };
        Some(if groups.contains(admin_group) {
            UserRole::Admin
        } else {
            UserRole::Normal
        })
    }

    /// The provider endpoints, discovered on first use so startup doesn't depend on the provider.
    fn discovery(&self) -> Result<&Discovery> {
        if let Some(discovery) = self.discovery.get() {
            return Ok(discovery);
        }
        let discovery: Discovery = fetch_json(Request::get(format!(
            "{}/.well-known/openid-configuration",
            self.issuer.trim_end_matches('/')
        )))
        .context("can't fetch OIDC discovery document")?;
        ensure!(
            discovery.issuer == self.issuer,
            "OIDC discovery issuer {} does not match OIDC_ISSUER {}",
            discovery.issuer,
            self.issuer
        );
        for endpoint in [
            &discovery.authorization_endpoint,
            &discovery.token_endpoint,
            &discovery.userinfo_endpoint,
        ] {
            ensure!(
                endpoint.starts_with("https://"),
                "OIDC endpoint is not HTTPS: {endpoint}"
            );
        }
        Ok(self.discovery.get_or_init(|| discovery))
    }

    /// Start a login: returns the provider authorization URL and the `Set-Cookie` value that
    /// binds the login to this browser. A login with an app challenge is handed over to that app,
    /// on the port of this computer where a desktop app waits for it.
    pub(crate) fn start_login(
        &self,
        app_challenge: Option<String>,
        app_port: Option<u16>,
    ) -> Result<(String, String)> {
        let authorization_endpoint = &self.discovery()?.authorization_endpoint;
        let login = LoginCookie {
            state: random_token(),
            nonce: random_token(),
            code_verifier: Zeroizing::new(random_token()),
            created_at: Timestamp::now().as_second(),
            app_challenge,
            app_port,
        };
        let code_challenge = code_challenge(&login.code_verifier);

        let query = serde_urlencoded::to_string([
            ("response_type", "code"),
            ("client_id", &self.client_id),
            ("redirect_uri", &self.redirect_uri),
            ("scope", "openid email profile offline_access"),
            ("state", &login.state),
            ("nonce", &login.nonce),
            ("code_challenge", &code_challenge),
            ("code_challenge_method", "S256"),
        ])?;
        let separator = if authorization_endpoint.contains('?') {
            '&'
        } else {
            '?'
        };
        Ok((
            format!("{authorization_endpoint}{separator}{query}"),
            self.login_cookie(&login.encode(), OIDC_LOGIN_EXPIRY_SECONDS),
        ))
    }

    /// The `Set-Cookie` value that removes the login cookie.
    pub(crate) fn clear_login_cookie(&self) -> String {
        self.login_cookie("", 0)
    }

    fn login_cookie(&self, value: &str, max_age: u64) -> String {
        let secure = if self.redirect_uri.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        format!(
            "{}={value}; Path=/api/auth/oidc/callback; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}",
            self.login_cookie
        )
    }

    /// Finish a login: exchange the authorization code and return the confirmed identity, or
    /// `None` when the provider or this server rejects the login.
    pub(crate) fn finish_login(
        &self,
        code: &str,
        state: &str,
        req: &Request,
    ) -> Option<FinishedLogin> {
        self.try_finish_login(code, state, req)
            .inspect_err(|err| log::warn!("OIDC login rejected: {err:#}"))
            .ok()
    }

    fn try_finish_login(&self, code: &str, state: &str, req: &Request) -> Result<FinishedLogin> {
        let login = req
            .cookie(self.login_cookie)
            .and_then(LoginCookie::decode)
            .context("no login started in this browser")?;
        ensure!(
            login.state == state,
            "state does not match the login started in this browser"
        );
        ensure!(!login.is_expired(), "login is expired");

        let tokens = self
            .request_tokens(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.redirect_uri),
                ("code_verifier", &login.code_verifier),
            ])?
            .context("provider rejected the code")?;
        let claims = decode_id_token(tokens.id_token.as_deref().context("no ID token")?)?;
        self.validate_claims(&claims, &login.nonce)?;

        let identity = self.user_info(&tokens.access_token)?;
        ensure!(
            identity.subject == claims.sub,
            "userinfo subject does not match ID token subject"
        );
        Ok(FinishedLogin {
            identity,
            refresh_token: tokens.refresh_token,
            app_challenge: login.app_challenge,
            app_port: login.app_port,
        })
    }

    /// Get new tokens with the refresh token of a session, `None` when the provider ended the
    /// grant, like for a disabled user or one that lost access to this app.
    pub(crate) fn refresh(&self, refresh_token: &str) -> Result<Option<TokenResponse>> {
        self.request_tokens(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
    }

    /// The identity of the user of an access token
    pub(crate) fn user_info(&self, access_token: &str) -> Result<OidcIdentity> {
        let user_info: UserInfo = fetch_json(
            Request::get(&self.discovery()?.userinfo_endpoint).bearer_auth(access_token),
        )
        .context("userinfo request failed")?;
        Ok(user_info.into())
    }

    /// Request tokens for a grant, `None` when the provider rejects the grant
    fn request_tokens(&self, grant: &[(&str, &str)]) -> Result<Option<TokenResponse>> {
        let mut params = grant.to_vec();
        params.extend([
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
        ]);
        let res = Request::post(&self.discovery()?.token_endpoint)
            .header("Accept", "application/json")
            .urlencoded(&params)
            .fetch()
            .map_err(|err| anyhow!("token request failed: {err}"))?;
        if res.status == Status::BadRequest
            && serde_json::from_slice::<OAuthError>(&res.body)
                .is_ok_and(|err| err.error == "invalid_grant")
        {
            return Ok(None);
        }
        ensure!(
            res.status == Status::Ok,
            "token request failed: status {}",
            res.status as u16
        );
        let tokens: TokenResponse = serde_json::from_slice(&res.body)?;
        ensure!(
            tokens.token_type.eq_ignore_ascii_case("bearer"),
            "unsupported token type {}",
            tokens.token_type
        );
        Ok(Some(tokens))
    }

    fn validate_claims(&self, claims: &IdTokenClaims, nonce: &str) -> Result<()> {
        ensure!(claims.iss == self.issuer, "wrong issuer {}", claims.iss);
        let audience_ok = match &claims.aud {
            Audience::One(aud) => *aud == self.client_id,
            Audience::Many(auds) => {
                auds.contains(&self.client_id)
                    && (auds.len() == 1 || claims.azp.as_ref() == Some(&self.client_id))
            }
        };
        ensure!(audience_ok, "ID token is not issued for this client");
        ensure!(
            claims.exp > Timestamp::now().as_second(),
            "ID token is expired"
        );
        ensure!(
            claims.nonce.as_deref() == Some(nonce),
            "ID token nonce does not match"
        );
        Ok(())
    }
}

impl LoginCookie {
    fn encode(&self) -> Zeroizing<String> {
        let mut value = format!(
            "{}.{}.{}.{}.{}",
            self.state,
            self.nonce,
            *self.code_verifier,
            self.created_at,
            self.app_challenge.as_deref().unwrap_or_default()
        );
        if let Some(port) = self.app_port {
            value.push_str(&format!(".{port}"));
        }
        Zeroizing::new(value)
    }

    fn decode(value: &str) -> Option<Self> {
        let mut parts = value.split('.');
        let (
            Some(state),
            Some(nonce),
            Some(code_verifier),
            Some(created_at),
            Some(app_challenge),
            app_port,
            None,
        ) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        )
        else {
            return None;
        };
        let app_port = app_port.map(str::parse).transpose().ok()?;
        Some(Self {
            state: state.to_string(),
            nonce: nonce.to_string(),
            code_verifier: Zeroizing::new(code_verifier.to_string()),
            created_at: created_at.parse().ok()?,
            app_challenge: Some(app_challenge.to_string()).filter(|value| !value.is_empty()),
            app_port,
        })
    }

    fn is_expired(&self) -> bool {
        let age = Timestamp::now().as_second() - self.created_at;
        !(0..OIDC_LOGIN_EXPIRY_SECONDS as i64).contains(&age)
    }
}

impl From<UserInfo> for OidcIdentity {
    fn from(user_info: UserInfo) -> Self {
        let non_empty = |value: Option<String>| {
            value
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let (first_name, last_name) = match (
            non_empty(user_info.given_name),
            non_empty(user_info.family_name),
        ) {
            (Some(given_name), Some(family_name)) => (given_name, family_name),
            // Providers like Authentik only send a full name
            (given_name, _) => {
                let name = non_empty(user_info.name).or(given_name).unwrap_or_default();
                match name.split_once(' ') {
                    Some((first, last)) => (first.to_string(), last.trim().to_string()),
                    None => (name, String::new()),
                }
            }
        };
        Self {
            subject: user_info.sub,
            email: user_info.email,
            email_verified: user_info.email_verified,
            first_name,
            last_name,
            groups: user_info.groups,
        }
    }
}

// MARK: Utils
fn required_env(name: &str) -> Result<String> {
    env::var(name).map_err(|_| anyhow!("{name} must be set when OIDC login is enabled"))
}

fn fetch_json<T: DeserializeOwned>(req: Request) -> Result<T> {
    let res = req
        .header("Accept", "application/json")
        .fetch()
        .map_err(|err| anyhow!("{err}"))?;
    ensure!(res.status == Status::Ok, "status {}", res.status as u16);
    Ok(serde_json::from_slice(&res.body)?)
}

fn decode_id_token(id_token: &str) -> Result<IdTokenClaims> {
    let mut parts = id_token.split('.');
    let (Some(_), Some(payload), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        bail!("ID token is not a JWT");
    };
    let payload = BASE64_URL_SAFE_NO_PAD
        .decode(payload)
        .context("ID token payload is not base64url")?;
    serde_json::from_slice(&payload).context("ID token payload is not valid")
}

// MARK: Tests
#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::auth::crypto::is_code_challenge;

    fn with_cookie(cookie: &str) -> Request {
        Request::new().header("Cookie", cookie)
    }

    pub(crate) fn test_oidc_client() -> OidcClient {
        test_oidc_client_with_provider("https://auth.example.com/application/o")
    }

    /// A test client of the provider with the endpoints `/authorize`, `/token` and `/userinfo`
    pub(crate) fn test_oidc_client_with_provider(provider: &str) -> OidcClient {
        OidcClient {
            name: "Authentik".to_string(),
            admin_group: None,
            issuer: "https://auth.example.com/application/o/app/".to_string(),
            client_id: "client".to_string(),
            client_secret: Zeroizing::new("secret".to_string()),
            redirect_uri: "https://2fa.example.com/auth/callback".to_string(),
            login_cookie: "small_web_framework_oidc_login",
            discovery: OnceLock::from(Discovery {
                issuer: "https://auth.example.com/application/o/app/".to_string(),
                authorization_endpoint: format!("{provider}/authorize/"),
                token_endpoint: format!("{provider}/token"),
                userinfo_endpoint: format!("{provider}/userinfo"),
            }),
        }
    }

    fn claims(aud: Audience, azp: Option<&str>, exp: i64, nonce: Option<&str>) -> IdTokenClaims {
        IdTokenClaims {
            iss: "https://auth.example.com/application/o/app/".to_string(),
            sub: "subject".to_string(),
            aud,
            azp: azp.map(str::to_string),
            exp,
            nonce: nonce.map(str::to_string),
        }
    }

    fn user_info(name: Option<&str>, given: Option<&str>, family: Option<&str>) -> UserInfo {
        UserInfo {
            sub: "subject".to_string(),
            email: Some("john@example.com".to_string()),
            email_verified: true,
            name: name.map(str::to_string),
            given_name: given.map(str::to_string),
            family_name: family.map(str::to_string),
            groups: None,
        }
    }

    #[test]
    fn test_auth_methods_parse() {
        let methods = |password, oidc| AuthMethods { password, oidc };
        assert_eq!(
            "password".parse::<AuthMethods>().unwrap(),
            methods(true, false)
        );
        assert_eq!("oidc".parse::<AuthMethods>().unwrap(), methods(false, true));
        assert_eq!(
            "password,oidc".parse::<AuthMethods>().unwrap(),
            methods(true, true)
        );
        assert_eq!(
            " oidc , password ".parse::<AuthMethods>().unwrap(),
            methods(true, true)
        );
        assert!("".parse::<AuthMethods>().is_err());
        assert!("password,".parse::<AuthMethods>().is_err());
        assert!("both".parse::<AuthMethods>().is_err());
    }

    #[test]
    fn test_start_login() {
        let client = test_oidc_client();
        let (url, set_cookie) = client.start_login(None, None).unwrap();
        assert!(url.starts_with("https://auth.example.com/application/o/authorize/?"));
        let query: HashMap<String, String> =
            serde_urlencoded::from_str(url.split_once('?').unwrap().1).unwrap();
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["client_id"], "client");
        assert_eq!(
            query["redirect_uri"],
            "https://2fa.example.com/auth/callback"
        );
        assert_eq!(query["scope"], "openid email profile offline_access");
        assert_eq!(query["code_challenge_method"], "S256");

        assert!(set_cookie.ends_with(
            "; Path=/api/auth/oidc/callback; Max-Age=600; HttpOnly; SameSite=Lax; Secure"
        ));
        let login = LoginCookie::decode(
            with_cookie(&set_cookie)
                .cookie("small_web_framework_oidc_login")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(login.state, query["state"]);
        assert_eq!(login.nonce, query["nonce"]);
        assert_eq!(
            code_challenge(&login.code_verifier),
            query["code_challenge"]
        );
        assert_eq!(login.app_challenge, None);
        assert!(!login.is_expired());
    }

    #[test]
    fn test_start_login_for_app() {
        let client = test_oidc_client();
        let app_challenge = code_challenge("app verifier");
        let decode = |set_cookie: &str| {
            LoginCookie::decode(
                with_cookie(set_cookie)
                    .cookie("small_web_framework_oidc_login")
                    .unwrap(),
            )
            .unwrap()
        };
        let (_, set_cookie) = client
            .start_login(Some(app_challenge.clone()), None)
            .unwrap();
        let login = decode(&set_cookie);
        assert_eq!(login.app_challenge, Some(app_challenge.clone()));
        assert_eq!(login.app_port, None);

        let (_, set_cookie) = client
            .start_login(Some(app_challenge.clone()), Some(49152))
            .unwrap();
        let login = decode(&set_cookie);
        assert_eq!(login.app_challenge, Some(app_challenge));
        assert_eq!(login.app_port, Some(49152));
    }

    #[test]
    fn test_is_code_challenge() {
        assert!(is_code_challenge(&code_challenge("verifier")));
        assert!(!is_code_challenge(""));
        assert!(!is_code_challenge(&"a".repeat(42)));
        assert!(!is_code_challenge(&format!("{}.", "a".repeat(42))));
        assert!(!is_code_challenge(&format!("{}=", "a".repeat(42))));
    }

    #[test]
    fn test_app_logins() {
        let logins = AppLogins::default();
        let user_id = Uuid::now_v7();
        let challenge = code_challenge("verifier");

        // The code is collected once and only with the verifier of the challenge
        let code = logins
            .insert(challenge.clone(), user_id, Some("refresh".to_string()))
            .unwrap();
        assert_eq!(logins.take("other", "verifier"), None);
        assert_eq!(
            logins.take(&code, "verifier"),
            Some((user_id, Some("refresh".to_string())))
        );
        assert_eq!(logins.take(&code, "verifier"), None);

        // A wrong verifier uses up the code too
        let code = logins.insert(challenge, user_id, None).unwrap();
        assert_eq!(logins.take(&code, "other verifier"), None);
        assert_eq!(logins.take(&code, "verifier"), None);
    }

    #[test]
    fn test_finish_login_rejects_unbound_state() {
        let client = test_oidc_client();
        let login = LoginCookie {
            state: "state".to_string(),
            nonce: "nonce".to_string(),
            code_verifier: Zeroizing::new("verifier".to_string()),
            created_at: Timestamp::now().as_second(),
            app_challenge: None,
            app_port: None,
        };
        let cookie = format!(
            "other=1; small_web_framework_oidc_login={}",
            *login.encode()
        );

        // No cookie, another state or a garbage cookie fail before contacting the provider
        assert!(
            client
                .finish_login("code", "state", &Request::new())
                .is_none()
        );
        assert!(
            client
                .finish_login("code", "other", &with_cookie(&cookie))
                .is_none()
        );
        assert!(
            client
                .finish_login(
                    "code",
                    "state",
                    &with_cookie("small_web_framework_oidc_login=a.b")
                )
                .is_none()
        );

        let expired = LoginCookie {
            created_at: Timestamp::now().as_second() - OIDC_LOGIN_EXPIRY_SECONDS as i64,
            ..login
        };
        assert!(expired.is_expired());
        let cookie = format!("small_web_framework_oidc_login={}", *expired.encode());
        assert!(
            client
                .finish_login("code", "state", &with_cookie(&cookie))
                .is_none()
        );
    }

    #[test]
    fn test_validate_claims() {
        let client = test_oidc_client();
        let exp = Timestamp::now().as_second() + 60;
        let one = || Audience::One("client".to_string());

        assert!(
            client
                .validate_claims(&claims(one(), None, exp, Some("nonce")), "nonce")
                .is_ok()
        );
        assert!(
            client
                .validate_claims(
                    &claims(
                        Audience::Many(vec!["client".to_string(), "other".to_string()]),
                        Some("client"),
                        exp,
                        Some("nonce")
                    ),
                    "nonce"
                )
                .is_ok()
        );

        let mut wrong_issuer = claims(one(), None, exp, Some("nonce"));
        wrong_issuer.iss = "https://evil.example.com/".to_string();
        assert!(client.validate_claims(&wrong_issuer, "nonce").is_err());
        assert!(
            client
                .validate_claims(
                    &claims(Audience::One("other".to_string()), None, exp, Some("nonce")),
                    "nonce"
                )
                .is_err()
        );
        assert!(
            client
                .validate_claims(
                    &claims(
                        Audience::Many(vec!["client".to_string(), "other".to_string()]),
                        None,
                        exp,
                        Some("nonce")
                    ),
                    "nonce"
                )
                .is_err()
        );
        assert!(
            client
                .validate_claims(&claims(one(), None, exp - 120, Some("nonce")), "nonce")
                .is_err()
        );
        assert!(
            client
                .validate_claims(&claims(one(), None, exp, Some("other")), "nonce")
                .is_err()
        );
        assert!(
            client
                .validate_claims(&claims(one(), None, exp, None), "nonce")
                .is_err()
        );
    }

    #[test]
    fn test_decode_id_token() {
        let payload = BASE64_URL_SAFE_NO_PAD.encode(
            r#"{"iss":"https://auth.example.com/","sub":"subject","aud":["client"],"exp":1,"nonce":"n"}"#,
        );
        let claims = decode_id_token(&format!("header.{payload}.signature")).unwrap();
        assert_eq!(claims.sub, "subject");
        assert_eq!(claims.nonce.as_deref(), Some("n"));
        assert!(decode_id_token("not-a-jwt").is_err());
        assert!(decode_id_token(&format!("a.{payload}.b.c")).is_err());
    }

    #[test]
    fn test_synced_role() {
        let mut client = test_oidc_client();
        let identity = |groups: Option<&[&str]>| OidcIdentity {
            groups: groups.map(|groups| groups.iter().map(|g| g.to_string()).collect()),
            ..OidcIdentity::from(user_info(None, None, None))
        };

        // Roles aren't synced without an admin group
        assert_eq!(client.synced_role(&identity(Some(&["admins"]))), None);

        client.admin_group = Some("admins".to_string());
        assert_eq!(
            client.synced_role(&identity(Some(&["users", "admins"]))),
            Some(UserRole::Admin)
        );
        assert_eq!(
            client.synced_role(&identity(Some(&["authentik Admins"]))),
            Some(UserRole::Normal)
        );
        assert_eq!(
            client.synced_role(&identity(Some(&[]))),
            Some(UserRole::Normal)
        );
        // A missing claim keeps the role, so a broken mapping can't demote everyone
        assert_eq!(client.synced_role(&identity(None)), None);
    }

    #[test]
    fn test_identity_names() {
        let identity = OidcIdentity::from(user_info(None, Some("John"), Some("Doe")));
        assert_eq!(
            (identity.first_name.as_str(), identity.last_name.as_str()),
            ("John", "Doe")
        );

        // Authentik sends the full name as name and given_name
        let full = "Bastiaan van der Plaat";
        let identity = OidcIdentity::from(user_info(Some(full), Some(full), None));
        assert_eq!(identity.first_name, "Bastiaan");
        assert_eq!(identity.last_name, "van der Plaat");

        let identity = OidcIdentity::from(user_info(Some("John"), None, Some(" ")));
        assert_eq!(
            (identity.first_name.as_str(), identity.last_name.as_str()),
            ("John", "")
        );
    }
}

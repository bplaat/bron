/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The connection with the server the user is logged in to.

use std::fmt::{self, Display, Formatter};
use std::io::{self, Read};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use anyhow::Result;
use bassiemusic_shared::api;
use bassiemusic_shared::context::Context;
use serde::Serialize;
use serde::de::DeserializeOwned;
use small_http::{Method, Request, Response, ResponseStream, Status};
use url::Url;
use uuid::Uuid;

use crate::secrets::Secrets;
use crate::settings::{self, SERVER_EMAIL, SERVER_URL, SERVER_USER_ID};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_JSON_SIZE: u64 = 256 * 1024 * 1024;
const MAX_COVER_SIZE: u64 = 20 * 1024 * 1024;

const USER_AGENT: &str = concat!(
    "BassieMusic/",
    env!("CARGO_PKG_VERSION"),
    cfg_select! {
        target_os = "macos" => " (Macintosh; Mac OS X)",
        windows => " (Windows NT 10.0)",
        _ => " (X11; Linux)",
    }
);

// MARK: ServerError
/// Why the server gave no usable answer
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ServerError {
    /// There is no account or its session ended
    LoggedOut,
    /// There was no answer
    Unreachable,
    /// The server refused the request
    Status(Status),
}

impl Display for ServerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoggedOut => write!(f, "Not logged in to the server"),
            Self::Unreachable => write!(f, "The server can't be reached"),
            Self::Status(status) => write!(f, "The server answered {status}"),
        }
    }
}

impl std::error::Error for ServerError {}

// MARK: Account
/// The account of the user on the server
#[derive(Clone)]
pub(crate) struct Account {
    /// Origin of the server
    pub url: String,
    pub email: String,
    pub user_id: Uuid,
    /// None when the session ended
    pub token: Option<String>,
}

impl Account {
    fn secret_name(&self) -> String {
        format!("{} {}", self.url, self.email)
    }
}

/// The origin of the address of a server, none when it is not valid or not encrypted. Only this
/// computer is trusted without encryption.
pub(crate) fn parse_url(address: &str) -> Option<String> {
    // The scheme is optional, like in the address bar of a browser
    let address = address.trim();
    let url = if address.contains("://") {
        Url::parse(address)
    } else {
        Url::parse(&format!("https://{address}"))
    }
    .ok()?;
    let host = url.host().filter(|host| !host.is_empty())?;
    let is_local = matches!(host, "localhost" | "127.0.0.1" | "::1");
    if url.userinfo().is_some() || !(url.scheme() == "https" || url.scheme() == "http" && is_local)
    {
        return None;
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let port = url.port().map(|port| format!(":{port}"));
    Some(format!(
        "{}://{host}{}",
        url.scheme(),
        port.unwrap_or_default()
    ))
}

// MARK: Server
/// Sends requests with the session of the user
pub(crate) struct Server {
    library: Context,
    secrets: Arc<dyn Secrets>,
    account: RwLock<Option<Account>>,
}

impl Server {
    /// Load the account of the last time
    pub(crate) fn new(library: Context, secrets: Arc<dyn Secrets>) -> Result<Self> {
        let database = &library.database;
        let mut account = match (
            settings::get(database, SERVER_URL)?,
            settings::get(database, SERVER_EMAIL)?,
            settings::get(database, SERVER_USER_ID)?,
        ) {
            (Some(url), Some(email), Some(user_id)) => Some(Account {
                url,
                email,
                user_id,
                token: None,
            }),
            _ => None,
        };
        if let Some(account) = &mut account {
            account.token = secrets.get(&account.secret_name());
        }
        Ok(Self {
            library,
            secrets,
            account: RwLock::new(account),
        })
    }

    pub(crate) fn account(&self) -> Option<Account> {
        self.account
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn is_logged_in(&self) -> bool {
        self.account()
            .is_some_and(|account| account.token.is_some())
    }

    /// Save a new account with its session, or forget the current one
    pub(crate) fn set_account(&self, account: Option<Account>) -> Result<()> {
        if let Some(old) = self.account() {
            self.secrets.set(&old.secret_name(), None);
        }
        let new = account.as_ref();
        for (key, value) in [
            (SERVER_URL, new.map(|account| account.url.clone())),
            (SERVER_EMAIL, new.map(|account| account.email.clone())),
            (
                SERVER_USER_ID,
                new.map(|account| account.user_id.to_string()),
            ),
        ] {
            settings::set(&self.library.database, key, value)?;
        }
        if let Some(account) = new {
            self.secrets
                .set(&account.secret_name(), account.token.as_deref());
        }
        self.library.set_remote_online(account.is_some());
        *self.account.write().unwrap_or_else(PoisonError::into_inner) = account;
        Ok(())
    }

    /// Everything that was synced stays when the session ends, the user has to log in again
    fn end_session(&self, token: &str) {
        let mut account = self.account.write().unwrap_or_else(PoisonError::into_inner);
        // There can already be a new session
        if let Some(account) = &mut *account
            && account.token.as_deref() == Some(token)
        {
            log::info!("The session on the server has ended");
            account.token = None;
            self.secrets.set(&account.secret_name(), None);
            self.library.set_remote_online(false);
        }
    }

    /// The connection was lost, everything pauses until the next sync succeeds
    pub(crate) fn set_offline(&self) {
        self.library.set_remote_online(false);
    }

    // MARK: Requests
    /// Send a request with the session of the user
    pub(crate) fn fetch(
        &self,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Vec<u8>>,
    ) -> Result<ResponseStream, ServerError> {
        let Some((url, token)) = self
            .account()
            .and_then(|account| Some((account.url, account.token?)))
        else {
            return Err(ServerError::LoggedOut);
        };
        let mut headers = headers.to_vec();
        let authorization = format!("Bearer {token}");
        headers.push(("Authorization", &authorization));
        match fetch(&url, method, path, &headers, body) {
            Ok(res) if res.status == Status::Unauthorized => {
                self.end_session(&token);
                Err(ServerError::LoggedOut)
            }
            Ok(res) => {
                self.library.set_remote_online(true);
                Ok(res)
            }
            Err(error) => {
                self.set_offline();
                Err(error)
            }
        }
    }

    /// Send a request and parse its answer
    pub(crate) fn fetch_json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&impl Serialize>,
    ) -> Result<T> {
        let body = body.map(serde_json::to_vec).transpose()?;
        let res = self.fetch(method, path, &[("Content-Type", "application/json")], body)?;
        if res.status != Status::Ok {
            return Err(ServerError::Status(res.status).into());
        }
        let mut json = Vec::new();
        if res.take(MAX_JSON_SIZE).read_to_end(&mut json).is_err() {
            self.set_offline();
            return Err(ServerError::Unreachable.into());
        }
        Ok(serde_json::from_slice(&json)?)
    }

    /// Get a cover that is not in the data folder yet, returns whether it exists
    pub(crate) fn load_cover(&self, id: &str) -> Result<bool> {
        let is_id = id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !is_id {
            return Ok(false);
        }
        if self.library.covers.open(id, None)?.is_some() {
            return Ok(true);
        }
        let res = self.fetch(Method::Get, &format!("/api/covers/{id}"), &[], None)?;
        if res.status != Status::Ok {
            return Ok(false);
        }
        let mut image = Vec::new();
        res.take(MAX_COVER_SIZE + 1).read_to_end(&mut image)?;
        // The id is the hash of the image
        Ok(self.library.covers.store(&image)?.as_deref() == Some(id))
    }

    /// Answer a request for the file of a track that is only on the server
    pub(crate) fn track_file(&self, req: &Request, track_id: Uuid) -> Result<Response> {
        let headers = ["Range", "If-Range", "If-None-Match", "If-Modified-Since"]
            .into_iter()
            .filter_map(|name| Some((name, req.headers.get(name)?)))
            .collect::<Vec<_>>();
        let path = format!("/api/tracks/{track_id}/file");
        let mut res = match self.fetch(req.method, &path, &headers, None) {
            Ok(res) => res,
            Err(error) => {
                log::warn!("Can't stream track {track_id}: {error}");
                return Ok(Response::with_status(Status::BadGateway));
            }
        };
        let mut response = Response::with_status(res.status);
        for name in ["Accept-Ranges", "Content-Range", "ETag", "Last-Modified"] {
            if let Some(value) = res.headers.get(name) {
                response = response.header(name, value);
            }
        }
        if !matches!(res.status, Status::Ok | Status::PartialContent) {
            return Ok(response);
        }
        // The page must never get anything else than audio from its own origin
        let content_type = res.headers.get("Content-Type").unwrap_or_default();
        response = response.header(
            "Content-Type",
            if content_type.starts_with("audio/") {
                content_type
            } else {
                "application/octet-stream"
            },
        );
        // The answer to a HEAD request has the length of the body it does not have
        let len = res.headers.get("Content-Length");
        match len.and_then(|len| len.parse().ok()) {
            Some(len) => Ok(response.stream(res, len)),
            None => {
                let mut body = Vec::new();
                res.read_to_end(&mut body)?;
                Ok(response.body(body))
            }
        }
    }

    /// The url of the file of a track for elements that can't send the session
    pub(crate) fn track_url(&self, track_id: Uuid) -> Result<String> {
        let account = self.account().ok_or(ServerError::LoggedOut)?;
        let path = "/api/media-token";
        let res = self.fetch_json::<api::MediaTokenResponse>(Method::Get, path, None::<&()>)?;
        Ok(format!(
            "{}/api/tracks/{track_id}/file?token={}",
            account.url, res.token
        ))
    }
}

/// Send a request, a proxy that can't reach the server is the same as no answer
fn fetch(
    url: &str,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Vec<u8>>,
) -> Result<ResponseStream, ServerError> {
    let mut req = Request::with_method_and_url(method, format!("{url}{path}"))
        .header("User-Agent", USER_AGENT);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    req.body = body;
    match req.fetch_stream(TIMEOUT) {
        Ok(res)
            if matches!(
                res.status,
                Status::BadGateway | Status::ServiceUnavailable | Status::GatewayTimeout
            ) =>
        {
            Err(ServerError::Unreachable)
        }
        Ok(res) => Ok(res),
        Err(error) => {
            log::info!("Can't reach {url}: {error}");
            Err(ServerError::Unreachable)
        }
    }
}

// MARK: Login
/// The answer to a login
pub(crate) enum LoginResult {
    /// The session of the user
    Success(Account),
    /// The fields are not valid
    Invalid(api::Report),
    /// The server refused it
    Refused(Status),
    /// There is no BassieMusic server at the address
    Unreachable,
}

/// Whether a BassieMusic server answers at the address, other websites get no logins
fn is_bassiemusic(url: &str) -> bool {
    let name = fetch(url, Method::Get, "/api", &[], None).and_then(read_text);
    name.is_ok_and(|name| name.starts_with("BassieMusic API"))
}

/// The login methods of a server
pub(crate) fn server_config(url: String) -> Result<api::DesktopServerConfig, ServerError> {
    if !is_bassiemusic(&url) {
        return Err(ServerError::Unreachable);
    }
    let res = fetch(&url, Method::Get, "/api/auth/config", &[], None)?;
    if res.status != Status::Ok {
        return Err(ServerError::Status(res.status));
    }
    let config: api::AuthConfigResponse =
        serde_json::from_str(&read_text(res)?).map_err(|_| ServerError::Unreachable)?;
    Ok(api::DesktopServerConfig {
        url,
        password_enabled: config.password_enabled,
        password_reset_enabled: config.password_reset_enabled,
        oidc_name: config.oidc_name,
    })
}

/// Log in to a server with a password
pub(crate) fn login(url: String, email: String, password: String) -> LoginResult {
    if !is_bassiemusic(&url) {
        return LoginResult::Unreachable;
    }
    let body = api::LoginBody {
        email: email.clone(),
        password,
    };
    match post_login(&url, "/api/auth/login", &body) {
        Ok(session) => LoginResult::Success(Account {
            url,
            email,
            user_id: session.user_id,
            token: Some(session.token),
        }),
        Err(result) => result,
    }
}

/// Collect a login that the browser finished with OIDC, with the verifier of its challenge
pub(crate) fn login_with_oidc(url: String, code: String, code_verifier: String) -> LoginResult {
    let body = api::OidcAppLoginBody {
        code,
        code_verifier,
    };
    let session = match post_login(&url, "/api/auth/oidc/app-login", &body) {
        Ok(session) => session,
        Err(result) => return result,
    };
    // The account is known by its email, which the login does not give
    let authorization = format!("Bearer {}", session.token);
    let headers = [("Authorization", authorization.as_str())];
    let user = fetch(&url, Method::Get, "/api/auth/validate", &headers, None)
        .and_then(read_text)
        .ok()
        .and_then(|json| serde_json::from_str::<api::AuthValidateResponse>(&json).ok());
    match user {
        Some(validated) => LoginResult::Success(Account {
            url,
            email: validated.user.email,
            user_id: session.user_id,
            token: Some(session.token),
        }),
        None => LoginResult::Unreachable,
    }
}

/// Post a login and read the session it gives
fn post_login(
    url: &str,
    path: &str,
    body: &impl Serialize,
) -> Result<api::LoginResponse, LoginResult> {
    let body = serde_json::to_vec(body).map_err(|_| LoginResult::Unreachable)?;
    let headers = [("Content-Type", "application/json")];
    let res = fetch(url, Method::Post, path, &headers, Some(body))
        .map_err(|_| LoginResult::Unreachable)?;
    let status = res.status;
    let json = read_text(res).map_err(|_| LoginResult::Unreachable)?;
    match status {
        Status::Ok => serde_json::from_str(&json).map_err(|_| LoginResult::Unreachable),
        Status::BadRequest => {
            Err(serde_json::from_str(&json).map_or(LoginResult::Unreachable, LoginResult::Invalid))
        }
        Status::Unauthorized | Status::Forbidden | Status::TooManyRequests => {
            Err(LoginResult::Refused(status))
        }
        _ => Err(LoginResult::Unreachable),
    }
}

fn read_text(res: ResponseStream) -> Result<String, ServerError> {
    io::read_to_string(res.take(MAX_JSON_SIZE)).map_err(|_| ServerError::Unreachable)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_parse_url() {
        for (address, expected) in [
            ("https://music.example.com", "https://music.example.com"),
            (" https://a.b:8443/login?x=1#y ", "https://a.b:8443"),
            ("http://localhost:8080/", "http://localhost:8080"),
            ("http://127.0.0.1", "http://127.0.0.1"),
            ("http://[::1]:80", "http://[::1]:80"),
            ("music.example.com", "https://music.example.com"),
            (" music.example.com/login ", "https://music.example.com"),
            ("localhost:8443", "https://localhost:8443"),
        ] {
            assert_eq!(parse_url(address).as_deref(), Some(expected), "{address}");
        }
        for address in [
            "",
            "http://music.example.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "https://user:password@example.com",
            "ftp://localhost",
            "file:///etc/passwd",
            "https://",
        ] {
            assert_eq!(parse_url(address), None, "{address}");
        }
    }
}

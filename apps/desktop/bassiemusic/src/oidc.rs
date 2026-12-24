/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Logins with OIDC in the browser, which hands the login over on a port of this computer.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bassiemusic_shared::api;
use small_web_framework::auth::{code_challenge, random_token};
use url::Url;

use crate::desktop::Desktop;
use crate::server::{LoginResult, login_with_oidc};

/// The server keeps a started login this long
const WAIT_TIME: Duration = Duration::from_secs(10 * 60);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_LINE: u64 = 8 * 1024;

const DONE_PAGE: &str =
    "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>BassieMusic</title></head>
<body style=\"font-family: sans-serif; text-align: center; padding: 4rem\">
<h1>BassieMusic</h1><p>You can close this page and go back to BassieMusic.</p></body></html>";

// MARK: OidcLogins
/// The login that waits for the browser, only the last one started counts
#[derive(Default)]
pub(crate) struct OidcLogins(Mutex<OidcState>);

#[derive(Default)]
struct OidcState {
    /// Changes with every login, so an older one stops waiting
    attempt: u64,
    status: Option<api::DesktopOidcLogin>,
}

impl OidcLogins {
    /// Whether the last login still waits or failed
    pub(crate) fn status(&self) -> Option<api::DesktopOidcLogin> {
        self.lock().status
    }

    /// Stop waiting for a login
    pub(crate) fn cancel(&self) {
        let mut state = self.lock();
        state.attempt += 1;
        state.status = None;
    }

    fn start(&self) -> u64 {
        let mut state = self.lock();
        state.attempt += 1;
        state.status = Some(api::DesktopOidcLogin::Waiting);
        state.attempt
    }

    fn is_current(&self, attempt: u64) -> bool {
        self.lock().attempt == attempt
    }

    fn finish(&self, attempt: u64, status: Option<api::DesktopOidcLogin>) {
        let mut state = self.lock();
        if state.attempt == attempt {
            state.status = status;
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, OidcState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// MARK: Login
impl Desktop {
    /// Start a login with OIDC at the server in the browser, returns the page where the user logs in
    pub(crate) fn start_oidc_login(self: &Arc<Self>, url: String) -> io::Result<String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let verifier = random_token();
        let authorize_url = format!(
            "{url}/api/auth/oidc/authorize?appChallenge={}&appPort={port}",
            code_challenge(&verifier)
        );

        let attempt = self.oidc.start();
        let desktop = self.clone();
        thread::Builder::new()
            .name("oidc".to_string())
            .spawn(move || {
                let status = match wait_for_code(&listener, || desktop.oidc.is_current(attempt)) {
                    Some(code) => match login_with_oidc(url, code, verifier) {
                        LoginResult::Success(account) => match desktop.log_in(account) {
                            Ok(()) => None,
                            Err(error) => {
                                log::error!("Can't save the login: {error:#}");
                                Some(api::DesktopOidcLogin::Failed)
                            }
                        },
                        _ => Some(api::DesktopOidcLogin::Failed),
                    },
                    None => Some(api::DesktopOidcLogin::Failed),
                };
                desktop.oidc.finish(attempt, status);
            })?;
        (self.open_url)(authorize_url.clone());
        Ok(authorize_url)
    }
}

/// Wait for the browser to bring the code of the login, none when it takes too long or the
/// login is not the current one anymore
fn wait_for_code(listener: &TcpListener, is_current: impl Fn() -> bool) -> Option<String> {
    let deadline = Instant::now() + WAIT_TIME;
    while Instant::now() < deadline && is_current() {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(code) = answer_browser(stream) {
                    return Some(code);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(POLL_INTERVAL);
            }
            Err(error) => {
                log::warn!("Can't wait for the login: {error}");
                return None;
            }
        }
    }
    None
}

/// Read the code of a request of the browser and answer it, none for other requests
fn answer_browser(mut stream: TcpStream) -> Option<String> {
    _ = stream.set_nonblocking(false);
    _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let mut line = String::new();
    BufReader::new(io::Read::take(&stream, MAX_REQUEST_LINE))
        .read_line(&mut line)
        .ok()?;
    let code = code_of_request_line(&line);
    let response = match code {
        Some(_) => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DONE_PAGE}",
            DONE_PAGE.len()
        ),
        None => {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    };
    _ = stream.write_all(response.as_bytes());
    code
}

/// The code of `GET /oidc?code=<code> HTTP/1.1`
fn code_of_request_line(line: &str) -> Option<String> {
    let mut parts = line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return None;
    };
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != "/oidc" {
        return None;
    }
    #[derive(serde::Deserialize)]
    struct Query {
        code: String,
    }
    let query = serde_urlencoded::from_str::<Query>(url.query()?).ok()?;
    Some(query.code).filter(|code| !code.is_empty())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_code_of_request_line() {
        assert_eq!(
            code_of_request_line("GET /oidc?code=abc%2Bd HTTP/1.1\r\n").as_deref(),
            Some("abc+d")
        );
        for line in [
            "GET /favicon.ico HTTP/1.1",
            "GET /oidc HTTP/1.1",
            "GET /oidc?code= HTTP/1.1",
            "POST /oidc?code=abc HTTP/1.1",
            "GET //evil.example/oidc?code=abc HTTP/1.1",
            "",
        ] {
            assert_eq!(code_of_request_line(line), None, "{line}");
        }
    }
}

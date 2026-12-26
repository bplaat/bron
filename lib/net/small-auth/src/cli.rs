/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The `api` subcommand of the servers, that sends requests to their API as an admin

use std::fs;
use std::io::{self, Read, Write};

use anyhow::{Context as _, Result, bail};
use small_http::{Method, Request, Response};

/// The lines of the `api` subcommand for the help of a server
pub const API_HELP: &str =
    "  api <method> <path> [<body>]  Send a request to the API as an admin and print the response
    --as <email>                  Email of the admin, the first admin by default
                                  The body is JSON, @<file> reads it from a file and - from stdin";

/// A request of the `api` subcommand
#[derive(Debug, PartialEq, Eq)]
pub struct ApiArgs {
    /// HTTP method
    pub method: Method,
    /// Path with the query, like `/api/users?limit=10`
    pub path: String,
    /// JSON body, `@<file>` or `-`
    pub body: Option<String>,
    /// Email of the admin to send the request as
    pub as_email: Option<String>,
}

impl ApiArgs {
    /// Parse the arguments after `api`
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut positional = Vec::new();
        let mut as_email = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--as" {
                as_email = Some(args.next().context("--as needs an email")?);
            } else {
                positional.push(arg);
            }
        }
        let mut positional = positional.into_iter();
        let (Some(method), Some(path)) = (positional.next(), positional.next()) else {
            bail!("Usage: api <method> <path> [<body>] [--as <email>]");
        };
        let method = method
            .to_uppercase()
            .parse()
            .map_err(|_| anyhow::anyhow!("Unknown method: {method}"))?;
        if !path.starts_with('/') {
            bail!("The path must start with /: {path}");
        }
        let body = positional.next();
        if let Some(extra) = positional.next() {
            bail!("Unexpected argument: {extra}");
        }
        Ok(Self {
            method,
            path,
            body,
            as_email,
        })
    }

    /// The request, with the body read from its file or stdin
    pub fn request(&self) -> Result<Request> {
        let req =
            Request::with_method_and_url(self.method, format!("http://localhost{}", self.path))
                .header("User-Agent", "api command");
        let Some(body) = &self.body else {
            return Ok(req);
        };
        let body = if body == "-" {
            let mut body = Vec::new();
            io::stdin().read_to_end(&mut body)?;
            body
        } else if let Some(path) = body.strip_prefix('@') {
            fs::read(path).with_context(|| format!("Can't read {path}"))?
        } else {
            body.clone().into_bytes()
        };
        // Icons and other files are sent as they are
        let is_json = matches!(body.first(), Some(b'{' | b'['));
        let content_type = if is_json {
            "application/json"
        } else {
            "application/octet-stream"
        };
        Ok(req.header("Content-Type", content_type).body(body))
    }
}

/// Print the status to stderr and the body to stdout, returns whether the status is a success
pub fn print_response(res: &Response) -> bool {
    eprintln!("{}", res.status);
    let mut stdout = io::stdout();
    _ = stdout.write_all(&res.body);
    if !res.body.is_empty() && !res.body.ends_with(b"\n") {
        _ = stdout.write_all(b"\n");
    }
    (res.status as u16) < 400
}

// MARK: Accounts
/// Send the request of the `api` subcommand with a session of an admin, that is removed afterwards
#[cfg(feature = "accounts")]
pub fn run_api(
    args: &ApiArgs,
    auth: &crate::Auth,
    handle: impl Fn(&Request) -> Response,
) -> Result<bool> {
    use std::time::Duration;

    use jiff::Timestamp;

    use crate::{Session, User, UserRole, hash_token, random_token};

    let admin = auth
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users WHERE role = ? AND (?2 IS NULL OR email = ?2)
                ORDER BY created_at LIMIT 1",
                User::columns()
            ),
            (UserRole::Admin, args.as_email.clone()),
        )?
        .next()
        .transpose()?;
    let Some(admin) = admin else {
        match &args.as_email {
            Some(email) => bail!("There is no admin with the email {email}"),
            None => bail!("There is no admin yet"),
        }
    };
    let req = args.request()?;
    let token = random_token();
    let session = Session {
        user_id: admin.id,
        token_hash: hash_token(&token),
        ip_address: "127.0.0.1".to_string(),
        client_name: Some("api command".to_string()),
        expires_at: Timestamp::now() + Duration::from_secs(60),
        ..Default::default()
    };
    let session_id = session.id;
    auth.insert_session(session)?;
    let res = handle(&req.header("Authorization", format!("Bearer {token}")));
    auth.database
        .execute("DELETE FROM sessions WHERE id = ?", session_id)?;
    Ok(print_response(&res))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    fn args(args: &[&str]) -> Result<ApiArgs> {
        ApiArgs::parse(args.iter().map(|arg| (*arg).to_string()))
    }

    #[test]
    fn parses_method_path_body_and_admin() {
        assert_eq!(
            args(&["post", "/api/users", "{}", "--as", "admin@example.com"]).unwrap(),
            ApiArgs {
                method: Method::Post,
                path: "/api/users".to_string(),
                body: Some("{}".to_string()),
                as_email: Some("admin@example.com".to_string()),
            }
        );
        assert_eq!(args(&["GET", "/api/users"]).unwrap().body, None);
    }

    #[test]
    fn refuses_wrong_arguments() {
        assert!(args(&["GET"]).is_err());
        assert!(args(&["FETCH", "/api"]).is_err());
        assert!(args(&["GET", "api/users"]).is_err());
        assert!(args(&["GET", "/api", "{}", "extra"]).is_err());
        assert!(args(&["GET", "/api", "--as"]).is_err());
    }

    #[test]
    fn sends_json_and_files() {
        let req = args(&["PUT", "/api/users/1?x=1", r#"{"a":1}"#])
            .unwrap()
            .request()
            .unwrap();
        assert_eq!(req.method, Method::Put);
        assert_eq!(req.url.path(), "/api/users/1");
        assert_eq!(req.url.query(), Some("x=1"));
        assert_eq!(req.headers.get("Content-Type"), Some("application/json"));

        let path = env::temp_dir().join(format!("small-auth-cli-{}.png", std::process::id()));
        fs::write(&path, b"\x89PNG").unwrap();
        let req = args(&["PUT", "/api/icon", &format!("@{}", path.display())])
            .unwrap()
            .request()
            .unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(req.body.as_deref(), Some(&b"\x89PNG"[..]));
        assert_eq!(
            req.headers.get("Content-Type"),
            Some("application/octet-stream")
        );
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::io::{self, Read, Write};

use anyhow::{Context as _, Result, anyhow, bail};
use small_http::{Method, Request, Response};

use super::Command;

/// The `api` command, which sends a request to the API as an admin and prints the body of the
/// response. `send` sends the request with a session of the admin of the email or the first admin,
/// [`send_as_admin`] does that for apps with accounts.
pub fn api(send: impl Fn(Request, Option<&str>) -> Result<Response> + 'static) -> Command {
    Command::new(
        "api",
        "Send a request to the API as an admin and print the response",
    )
    .arg("method", "HTTP method, like GET or POST")
    .arg("path", "Path with the query, like /api/users?limit=10")
    .optional_arg(
        "body",
        "JSON body, @<file> reads it from a file and - from stdin",
    )
    .option(
        "as",
        "email",
        "Email of the admin, the first admin by default",
    )
    .quiet()
    .run(move |args| {
        let req = request(args.value("method"), args.value("path"), args.get("body"))?;
        print_response(&send(req, args.get("as"))?)
    })
}

/// The request of the arguments, with the body read from its file or stdin
fn request(method: &str, path: &str, body: Option<&str>) -> Result<Request> {
    let method = method
        .to_uppercase()
        .parse::<Method>()
        .map_err(|_| anyhow!("Unknown method: {method}"))?;
    if !path.starts_with('/') {
        bail!("The path must start with /: {path}");
    }
    let req = Request::with_method_and_url(method, format!("http://localhost{path}"))
        .header("User-Agent", "api command");
    let Some(body) = body else {
        return Ok(req);
    };
    let body = if body == "-" {
        let mut body = Vec::new();
        io::stdin().read_to_end(&mut body)?;
        body
    } else if let Some(path) = body.strip_prefix('@') {
        fs::read(path).with_context(|| format!("Can't read {path}"))?
    } else {
        body.as_bytes().to_vec()
    };
    // Icons and other files are sent as they are
    let content_type = if matches!(body.first(), Some(b'{' | b'[')) {
        "application/json"
    } else {
        "application/octet-stream"
    };
    Ok(req.header("Content-Type", content_type).body(body))
}

/// Print the body to stdout, fails with the status of an error response
fn print_response(res: &Response) -> Result<()> {
    let mut stdout = io::stdout();
    stdout.write_all(&res.body)?;
    if !res.body.is_empty() && !res.body.ends_with(b"\n") {
        stdout.write_all(b"\n")?;
    }
    if res.status as u16 >= 400 {
        bail!("{}", res.status);
    }
    Ok(())
}

/// Send a request to the router with a short session of the admin of the email or the first admin,
/// that is removed afterwards
#[cfg(feature = "auth")]
pub fn send_as_admin<C: Clone + Send + Sync + 'static>(
    auth: &crate::auth::Auth,
    router: &small_router::Router<C>,
    req: Request,
    email: Option<&str>,
) -> Result<Response> {
    use std::time::Duration;

    use jiff::Timestamp;

    use crate::auth::{Session, User, UserRole, hash_token, random_token};

    let admin = auth.database.query_first::<User>(
        format!(
            "SELECT {} FROM users WHERE role = ? AND (?2 IS NULL OR email = ?2)
            ORDER BY created_at LIMIT 1",
            User::columns()
        ),
        (UserRole::Admin, email.map(str::to_string)),
    )?;
    let Some(admin) = admin else {
        match email {
            Some(email) => bail!("There is no admin with the email {email}"),
            None => bail!("There is no admin yet"),
        }
    };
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
    let res = router.handle(&req.bearer_auth(token));
    auth.database
        .execute("DELETE FROM sessions WHERE id = ?", session_id)?;
    Ok(res)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[test]
    fn test_request() {
        let req = request("put", "/api/users/1?x=1", Some(r#"{"a":1}"#)).unwrap();
        assert_eq!(req.method, Method::Put);
        assert_eq!(req.url.path(), "/api/users/1");
        assert_eq!(req.url.query(), Some("x=1"));
        assert_eq!(req.headers.get("Content-Type"), Some("application/json"));

        let path = env::temp_dir().join(format!(
            "small-web-framework-api-{}.png",
            std::process::id()
        ));
        fs::write(&path, b"\x89PNG").unwrap();
        let req = request("PUT", "/api/icon", Some(&format!("@{}", path.display()))).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(req.body.as_deref(), Some(&b"\x89PNG"[..]));
        assert_eq!(
            req.headers.get("Content-Type"),
            Some("application/octet-stream")
        );
    }

    #[test]
    fn test_request_errors() {
        assert!(request("FETCH", "/api", None).is_err());
        assert!(request("GET", "api/users", None).is_err());
    }

    #[cfg(feature = "auth")]
    #[test]
    fn test_send_as_admin() {
        use small_http::Status;

        use crate::auth::test_utils::create_test_user_with_session_and_role;
        use crate::auth::{Auth, UserRole};

        let auth = Auth::with_test_database();
        let router = crate::auth::test_utils::router(auth.clone());
        let req = || Request::get("http://localhost/api/auth/validate");
        assert!(send_as_admin(&auth, &router, req(), None).is_err());

        let (admin, _) = create_test_user_with_session_and_role(&auth, UserRole::Admin);
        let res = send_as_admin(&auth, &router, req(), None).unwrap();
        assert_eq!(res.status, Status::Ok);
        let res = send_as_admin(&auth, &router, req(), Some(&admin.email)).unwrap();
        assert_eq!(res.status, Status::Ok);
        assert!(send_as_admin(&auth, &router, req(), Some("nobody@example.com")).is_err());
        // Only the session of the admin is left
        let sessions = auth
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM sessions", ())
            .unwrap();
        assert_eq!(sessions, 1);
    }
}

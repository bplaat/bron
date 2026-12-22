/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_http::{Request, Response};

/// The session cookie of the PlaatAuth web app
pub(crate) const fn session_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-plaatauth_session"
    } else {
        "plaatauth_session"
    }
}

/// The forward auth session cookie on a protected host
pub(crate) const fn proxy_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-plaatauth_proxy"
    } else {
        "plaatauth_proxy"
    }
}

/// The cookie on a forward auth host that ties a login to the browser that started it
pub(crate) const fn proxy_state_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-plaatauth_state"
    } else {
        "plaatauth_state"
    }
}

/// The value of a cookie in the Cookie header
pub(crate) fn get_cookie<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers
        .get_all("Cookie")
        .flat_map(|header| header.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

/// A host-only HttpOnly cookie for the whole site
pub(crate) fn set_cookie(name: &str, value: &str, max_age_seconds: u64, secure: bool) -> String {
    format!(
        "{name}={value}; Path=/; Max-Age={max_age_seconds}; HttpOnly; SameSite=Lax{}",
        if secure { "; Secure" } else { "" }
    )
}

pub(crate) fn clear_cookie(name: &str, secure: bool) -> String {
    set_cookie(name, "", 0, secure)
}

/// Add a Set-Cookie header, keeping the ones already set
pub(crate) fn with_cookie(mut res: Response, cookie: String) -> Response {
    res.headers.append("Set-Cookie".to_string(), cookie);
    res
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_get_cookie() {
        let req =
            Request::get("http://localhost/").header("Cookie", "a=1; plaatauth_session=abc; b=2");
        assert_eq!(get_cookie(&req, "plaatauth_session"), Some("abc"));
        assert_eq!(get_cookie(&req, "c"), None);
    }

    #[test]
    fn test_set_cookie() {
        assert_eq!(
            set_cookie("__Host-a", "b", 60, true),
            "__Host-a=b; Path=/; Max-Age=60; HttpOnly; SameSite=Lax; Secure"
        );
        assert_eq!(
            clear_cookie("a", false),
            "a=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
        );
    }
}

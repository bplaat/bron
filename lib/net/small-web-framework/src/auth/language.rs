/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

/// The language of a user that follows the browser or device
pub const SYSTEM_LANGUAGE: &str = "system";

/// The language code to write to a user in. A user with the system language gets the first language
/// of the `Accept-Language` header of the request.
pub fn resolve_language<'a>(language: &'a str, accept_language: Option<&'a str>) -> &'a str {
    if language != SYSTEM_LANGUAGE {
        return language;
    }
    accept_language
        .and_then(|header| header.split([',', ';', '-']).next())
        .map_or("en", str::trim)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_language() {
        assert_eq!(resolve_language("en", Some("nl-NL,nl;q=0.9")), "en");
        assert_eq!(resolve_language("system", Some("nl-NL,nl;q=0.9,en")), "nl");
        assert_eq!(resolve_language("system", Some("nl;q=0.9")), "nl");
        assert_eq!(resolve_language("system", Some("en-US,nl")), "en");
        assert_eq!(resolve_language("system", None), "en");
    }
}

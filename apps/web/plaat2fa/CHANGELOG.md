# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Add an `api` command that sends requests to the API as an admin, for agents and scripts.
- Show the arguments and options of each command with `help <command>`.

### Changed

- Keep the session of the web app in an HttpOnly cookie instead of local storage, so scripts on the page can't read it. Everyone logs in again once.

### Fixed

- Skip Dutch name particles like "van der" and "vd" in avatar initials, so Bastiaan van der Plaat gives BP.
- Hand an OIDC login over to the app also when the browser is already logged in.

## [0.2.0] - 2026-12-31

### Added

- Listen on IPv6 as well as IPv4, and rate limit IPv6 clients per network.
- Answer HEAD requests.
- Set the log level with the `RUST_LOG` option.

### Changed

- Keep OIDC sessions for 6 months, checked with the provider every day, which applies role changes and ends the session when the access is taken away.
- Limit the lists of batch and sync requests to 1000 items.
- Log failed logins, refused rate limits, ended sessions and the status of each request.
- Print the whole error of a failed import.

### Fixed

- Parse requests by the HTTP/1.1 rules and stop slow requests after a minute.
- Read the `.env` file only from the working directory.

## [0.1.0] - 2026-12-23

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/plaat2fa%2Fv0.2.0...HEAD
[0.2.0]: https://github.com/bplaat/bron/releases/tag/plaat2fa%2Fv0.2.0
[0.1.0]: https://github.com/bplaat/bron/releases/tag/plaat2fa%2Fv0.1.0

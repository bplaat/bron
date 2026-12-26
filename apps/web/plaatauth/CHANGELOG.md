# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Add an `api` command that sends requests to the API as an admin, for agents and scripts.
- Show the arguments and options of each command with `help <command>`.

### Fixed

- Skip Dutch name particles like "van der" and "vd" in avatar initials, so Bastiaan van der Plaat gives BP.
- Allow app addresses without a scheme, which get `http://` for local addresses and `https://` for others.

## [0.2.0] - 2026-12-31

### Added

- Listen on IPv6 as well as IPv4, and rate limit IPv6 clients per /64 network and per /48 network with a higher limit.
- Answer HEAD requests and serve files with ranges.
- Set the log level with the `RUST_LOG` option.

### Changed

- Keep sign-ins and refresh tokens for 6 months instead of 30 days.
- Ask the password before setting up two-factor authentication.
- Seed the admin with a random password that is logged once, instead of `Password123!`.
- Log failed logins, refused rate limits, invalid requests and the status of each request.

### Fixed

- Check the app access of the user when exchanging an authorization code.
- Store the login of a failed login only when it matches a user.
- Trust IPv4-mapped proxy addresses and strip the port of IPv6 forward auth hosts.
- Parse requests by the HTTP/1.1 rules and stop slow requests after a minute.
- Read the `.env` file only from the working directory.

## [0.1.0] - 2026-12-23

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/plaatauth%2Fv0.2.0...HEAD
[0.2.0]: https://github.com/bplaat/bron/releases/tag/plaatauth%2Fv0.2.0
[0.1.0]: https://github.com/bplaat/bron/releases/tag/plaatauth%2Fv0.1.0

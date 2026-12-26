# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Add an `api` command that sends requests to the API as an admin, for agents and scripts.

### Fixed

- Skip Dutch name particles like "van der" and "vd" in avatar initials, so Bastiaan van der Plaat gives BP.
- Hand an OIDC login over to the app also when the browser is already logged in.

## [0.1.0] - 2026-12-23

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/plaat2fa%2Fv0.1.0...HEAD
[0.1.0]: https://github.com/bplaat/bron/releases/tag/plaat2fa%2Fv0.1.0

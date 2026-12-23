# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [0.2.1] - 2026-12-23

### Changed

- Open the GitHub release of the new version from the update alert.

## [0.2.0] - 2026-12-23

### Fixed

- Read checkpoint ids that are stuck to their name, like "Post 63Bank speeltuin".
- Stop looking for missing checkpoints early when a number is misread.
- Stop scanning and show an error when another app takes the camera.
- Fix a crash when the map of a sheet is shown on Android 13 and older.

## [0.1.0] - 2026-12-23

### Added

- Scan the checkpoint sheets with the camera and put all checkpoints on a map.
- Export the checkpoints as a GPX file.
- Add checkpoint categories with their own color.
- Add, edit and delete locations.
- Add an app icon.

### Changed

- Rewrite the app in Java and Rust.
- Read RD coordinates with a prefix and suffix.

## [1.0] - 2026-02-22

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/hikeandseek%2Fv0.2.1...HEAD
[0.2.1]: https://github.com/bplaat/bron/releases/tag/hikeandseek%2Fv0.2.1
[0.2.0]: https://github.com/bplaat/bron/releases/tag/hikeandseek%2Fv0.2.0
[0.1.0]: https://github.com/bplaat/bron/tree/97c00fee8b122c98f2277223bbbe48d12eaed666
[1.0]: https://github.com/bplaat/bron/tree/2aec7c39899c7037f7f18d8e38cbe9cb525b2b60

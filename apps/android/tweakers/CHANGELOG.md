# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [2.0.0] - 2026-12-23

### Added

- Add pull to refresh.
- Show an alert when a new version is available, which opens its GitHub release.

### Changed

- Require Android 8.0 or newer.
- Restyle the app with Material 3 colors and shapes.
- Update the ad blocklist and leave out redundant subdomains, which makes it much smaller.
- Make the touch targets of the app bar icons bigger.
- Refine the app icon with a squircle outline.
- Keep the page loaded when a keyboard is connected or disconnected.

### Fixed

- Stop crashing on links without a host.
- Open the homepage when the app is opened with a view intent without a URL.

## [1.0.0] - 2024-08-17

### Changed

- Draw the app edge-to-edge behind the system bars.

### Fixed

- Fix the back gesture on Android 13 and newer.
- Fix the dark theme of the system bars.

## [0.1.0] - 2024-08-05

### Fixed

- Open the cookie wall inside the app.

## [0.1.2] - 2024-07-12

### Changed

- Target Android 15.

## [1.2] - 2024-06-11

### Added

- Add a monochrome app icon.

### Changed

- Target Android 14.
- Update the ad server blocklist.
- Use the dark theme of Tweakers instead of forcing the page dark.

### Fixed

- Fix a crash on empty lines in the ad server blocklist.
- Fix the dark mode colors.

## [1.1] - 2020-12-30

### Added

- Block ads with a blocklist of ad server hosts.
- Show a disconnected page with a retry button when there is no internet connection.

### Fixed

- Fix some layout and color bugs.
- Fix the non transparent background of the web view.

## [1.0] - 2020-12-24

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/tweakers%2Fv2.0.0...HEAD
[2.0.0]: https://github.com/bplaat/bron/releases/tag/tweakers%2Fv2.0.0
[1.0.0]: https://github.com/bplaat/bron/tree/b402279b908a733808baa0643d470ad22c88f957
[0.1.0]: https://github.com/bplaat/bron/tree/321be715731da4a754ddf52953f931a5366ba021
[0.1.2]: https://github.com/bplaat/bron/tree/769a7cb3e765516ab11dc62c889cd318d8add858
[1.2]: https://github.com/bplaat/bron/tree/036ccfe5c13a9e151309fa15fb531a87123cb4fe
[1.1]: https://github.com/bplaat/bron/tree/9de603100ac52c5370353a2bf89b9e3f2b024776
[1.0]: https://github.com/bplaat/bron/tree/cc8020b77d593e82f6e2882dd6b9b69782aeff70

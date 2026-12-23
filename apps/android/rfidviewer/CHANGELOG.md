# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [2.0.0] - 2026-12-23

### Added

- Show an alert when a new version is available, which opens its GitHub release.
- Use the per-app language setting of Android 13 and newer.
- Label the icon buttons for screen readers.

### Changed

- Require Android 8.0 or newer.
- Restyle the app with Material 3, with an app bar that changes color on scroll and outlined text fields with floating labels in the write form.
- Make the touch targets of the app bar icons bigger.
- Give all list items a minimum height of 56dp.
- Limit the width of the settings on large screens.
- Refine the app icon with a squircle outline.

### Fixed

- Only show printable ASCII characters in the text column of the card data.
- Stop pinning the orientation and screen size when applying the theme and language.

## [1.0.0] - 2024-08-17

### Changed

- Change the package name to nl.plaatsoft.rfidviewer.
- Move the settings into an options menu in the app bar.
- Draw the app edge-to-edge behind the system bars.
- Remove the cancel button from the settings dialogs.

### Fixed

- Fix reading Mifare Classic cards.
- Fix the back gesture on Android 13 and newer.

## [0.1.0] - 2024-08-05

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/rfidviewer%2Fv2.0.0...HEAD
[2.0.0]: https://github.com/bplaat/bron/releases/tag/rfidviewer%2Fv2.0.0
[1.0.0]: https://github.com/bplaat/bron/tree/b402279b908a733808baa0643d470ad22c88f957
[0.1.0]: https://github.com/bplaat/bron/tree/9f1e14e44d6768775d736ea8ad8c436df3d005bc

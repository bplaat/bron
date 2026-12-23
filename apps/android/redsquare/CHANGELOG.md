# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [2.0.0] - 2026-12-23

### Added

- Show an alert when a new version is available, which opens its GitHub release.
- Use the per-app language setting of Android 13 and newer.

### Changed

- Require Android 8.0 or newer.
- Restyle the app with Material 3, only highlight the play button in the menu and show ripples on the buttons and the about label.
- Draw the game behind the display cutout.
- Refine the app icon with a squircle outline.
- Mark the app as a game for the launcher and the system.
- Keep the game running when a keyboard is connected or disconnected.

### Fixed

- Shorten long labels instead of breaking the layout with very large text sizes.
- Stop pinning the orientation and screen size when applying the theme and language.
- Center the start position and the timer text exactly.
- Start the game reliably on older Android versions.

## [1.1.0] - 2025-05-27

### Changed

- Submit scores to and load the global highscores from the PlaatSoft score service.
- Save the play time and level with each local highscore.
- Make the dark theme the default theme.

## [1.0.0] - 2024-08-17

### Changed

- Update the edge to edge app theme and keep the content clear of the system bars.
- Use the new back gesture handling of Android 13 and newer.

## [0.1.0] - 2024-08-05

### Added

- Add a monochrome app icon for themed icons.

### Changed

- Draw the game over the display cutout.
- Target Android 15.

### Fixed

- Hide the system bars with the new window insets API on Android 11 and newer.
- Fix some bugs in the game.

## [1.1] - 2020-11-08

### Added

- Add a light theme and a language and theme selector in the settings.

### Changed

- Require Android 5.0 or newer.

### Fixed

- Fix some bugs.

## [1.0] - 2020-10-18

### Added

- Add global highscores.

### Changed

- Target Android 11.

## [0.3] - 2020-03-26

### Added

- Add a help page and a settings page.
- Save the highscores on the device.
- Add a new app icon.

### Fixed

- Fix some small bugs.

## [0.2] - 2020-03-26

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/redsquare%2Fv2.0.0...HEAD
[2.0.0]: https://github.com/bplaat/bron/releases/tag/redsquare%2Fv2.0.0
[1.1.0]: https://github.com/bplaat/bron/tree/81aa76fe3c84c36a236925dc06f5224fc1912b10
[1.0.0]: https://github.com/bplaat/bron/tree/b402279b908a733808baa0643d470ad22c88f957
[0.1.0]: https://github.com/bplaat/bron/tree/af86b023cc5478364a0b3574f1981429fc26a154
[1.1]: https://github.com/bplaat/bron/tree/505116997c43874927b473bb5d2925758faff213
[1.0]: https://github.com/bplaat/bron/tree/65be5a0139d5dcd76cc396a19af1a6fe18747f17
[0.3]: https://github.com/bplaat/bron/tree/049a6e7564f5f0eba6184520e97c070d65e265c2
[0.2]: https://github.com/bplaat/bron/tree/e65cf5b31c9a004d528fa8debc027fb426439814

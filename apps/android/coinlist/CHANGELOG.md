# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [2.0.0] - 2026-12-23

### Added

- Follow the app language chosen in the Android system settings.
- Label the icon buttons for screen readers.

### Changed

- Rewrite the app with native Android views in a Material 3 style with an edge-to-edge layout and refined squircle app icon.
- Change the app bar color on scroll and give the coins a rounded ripple.
- Limit the width of the coins and the settings on large screens.
- Decode the coin icons at the size they are shown.
- Open the GitHub release of the new version from the update alert.
- Change the app id from `ml.coinlist.android` to `nl.plaatsoft.coinlist`.
- Require Android 8.0 or newer.

## [1.1.0] - 2026-01-30

### Added

- Ask to rate the app.
- Show an alert when a new version of the app is available.

### Changed

- Make the hit box of the app bar icons bigger.

### Fixed

- Fix parsing the coins data.
- Fix the layout with an extremely large text size.

## [1.0.0] - 2024-08-17

### Changed

- Animate the background of the coins and global info when they are loaded.
- Animate the star button.
- Use an edge-to-edge layout.
- Remove the cancel button from the settings dialogs.
- Use the new back gesture handling on Android 13 and newer.

## [0.1.0] - 2024-08-05

### Changed

- Target Android 15.

## [1.2] - 2024-06-11

### Added

- Add a monochrome app icon.

### Changed

- Load the coins more efficiently.

### Fixed

- Fix running the app on Android 12.
- Fix bugs in image loading.
- Fix some small bugs.

## [1.1] - 2021-08-22

### Added

- Add an app icon.

### Changed

- Cache the coins data better.

### Fixed

- Fix the app icon and some other bugs.

## [1.0] - 2021-08-18

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/coinlist%2Fv2.0.0...HEAD
[2.0.0]: https://github.com/bplaat/bron/releases/tag/coinlist%2Fv2.0.0
[1.1.0]: https://github.com/bplaat/bron/tree/606ba9f8e4b6184d42a5af2210fae620a782b565
[1.0.0]: https://github.com/bplaat/bron/tree/b402279b908a733808baa0643d470ad22c88f957
[0.1.0]: https://github.com/bplaat/bron/tree/4b00701cbcdb5d63fed2763feaae14e43c4c7e74
[1.2]: https://github.com/bplaat/bron/tree/5b9411008a109b0baf54e4d932cdd5c7b18cb20c
[1.1]: https://github.com/bplaat/bron/tree/9e388f83cef10eb71deb39c46a19acc86c1bb237
[1.0]: https://github.com/bplaat/bron/tree/af2a010dc5d55e920cc63e6c96449aa55a7f29cc

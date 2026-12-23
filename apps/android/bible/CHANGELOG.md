# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [2.0.0] - 2026-12-23

### Added

- Add a daily notification with a Bible verse.
- Add swipeable chapter and song pages.
- Wrap the chapters around from Revelation 22 to Genesis 1 and back.
- Follow the app language chosen in the Android system settings.
- Label the icon buttons for screen readers.

### Changed

- Restyle the app with Material 3 colors, shapes, edge-to-edge layout and refined squircle app icons.
- Change the app bar color on scroll and extend the drawer behind the status bar.
- Center the active item in the book, chapter and song pickers.
- Remove the dividers from the drawer and search results and use rounded ripples.
- Center the text and limit the width of the settings on tablets and other large screens.
- Open the GitHub release of the new version from the update alert.
- Require Android 8.0 or newer.

### Fixed

- Show a page when there are no Bible translations instead of crashing.
- Fix layout issues on older Android versions, on tablets and when the window is resized.

## [1.5.0] - 2025-11-07

### Added

- Allow selecting multiple verses.
- Allow selecting the text of a whole song at once.
- Ask to rate the app.
- Show an alert when a new version of the app is available.

### Changed

- Unzip the Bible databases to the cache directory.

## [1.4.0] - 2025-05-28

### Added

- Add a menu item to open the last opened chapter.
- Open the German Bible by default when the device language is German.

### Fixed

- Pad the drawer for the system bars.

## [1.3.0] - 2025-01-09

### Added

- Add German Bible translations and German language support.

## [1.2.0] - 2024-11-24

### Added

- Add song bundles with a song view with previous and next buttons.
- Allow searching a song by its number.
- Remember the scroll position of the chapter and song views.

### Changed

- Scroll the picker dialogs to the active item.
- Make the hit box of the app bar icons bigger.

### Fixed

- Fix an error when opening a Bible book that does not exist.

## [1.1.0] - 2024-09-02

### Added

- Add the NBV 2004 translation.

### Changed

- Install and load the Bibles in the background.
- Replace the chapter view swipe gesture with buttons.
- Add padding when scrolling to a highlighted verse.

### Fixed

- Fix a crash when closing the search without a result.
- Fix a crash when clicking the book button while it is not available.
- Fix indexing the Bible files.

## [1.0.0] - 2024-09-01

### Added

- Add an app icon.
- Add a random chapter button.
- Add a search page.
- Show a page when a chapter is not available.
- Allow selecting the text of the Bible.

### Changed

- Use a gray color for the verse numbers.
- Use an edge-to-edge layout.
- Restyle the selector dialogs.

### Fixed

- Fix the size of the books layout.
- Fix running on Android 5.0.

## [0.1.0] - 2024-08-11

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/bible%2Fv2.0.0...HEAD
[2.0.0]: https://github.com/bplaat/bron/releases/tag/bible%2Fv2.0.0
[1.5.0]: https://github.com/bplaat/bron/tree/92e2485a277b265eafa78cfef4c594837a8962ef
[1.4.0]: https://github.com/bplaat/bron/tree/18718b92efd2376e532b457cda45fd25eba41ece
[1.3.0]: https://github.com/bplaat/bron/tree/5398347fe071128cfa63750fdc2c9557afbf5652
[1.2.0]: https://github.com/bplaat/bron/tree/af36733c1bb6e4b2ab01c5bfd5478b15cd2fe62e
[1.1.0]: https://github.com/bplaat/bron/tree/6eccbbb319ccfa1882532ba7eaf86f97378673dd
[1.0.0]: https://github.com/bplaat/bron/tree/0087953de3f52820f98f5ab9cbea38f8a019311b
[0.1.0]: https://github.com/bplaat/bron/tree/a97175d935fb60612e58287cb0d656199c89e45c

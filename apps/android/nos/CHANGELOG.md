# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

_Placeholder_

## [4.0.0] - 2026-12-23

### Added

- Add a politics tab.
- Feature the first article and show how old the articles are.
- Open the article photo full screen with zooming.
- Add a share button to the articles.
- Pull down to refresh the open tab, this replaces the refresh button.
- Show an alert when a new version is available, which opens its GitHub release.
- Support choosing the app language in the Android system settings.

### Changed

- Read the NOS RSS feeds directly instead of through a middleware API.
- Restyle the app with Material 3 colors and shapes, edge to edge with an app bar that changes color on scroll.
- Make the article text selectable and center the content on tablets and large screens.
- Refine the app icon with a squircle outline.
- Require Android 8.0 or newer.

### Fixed

- Show HTML escape sequences in the articles as the characters they stand for, and the full subtitle in bold.
- Fix layout issues on older Android versions, on tablets and when the window is resized.
- Stop selecting the same tab more than once.

## [3.0.0] - 2025-10-31

### Changed

- Load the articles and images on background threads instead of with the old AsyncTask.
- Target Android 12.

## [2.2] - 2020-11-06

### Added

- Choose the language and the theme in the settings, with an option to follow the system on Android 10 and newer.

### Changed

- Open the articles in a separate page.
- Require Android 5.0 or newer.

## [2.1] - 2020-10-18

### Changed

- Target Android 11.

## [2.0] - 2020-08-25

### Changed

- Style the system bars with the colors of the app theme.
- Change the app id to nl.plaatsoft.nos.android.
- Add launcher icons for older Android versions.

### Fixed

- Fix the status bar color and some bugs with the back button.

## [1.4] - 2019-12-14

### Added

- Add an economy tab.
- Add a dark theme option.
- Add an app icon.

## [1.3] - 2019-12-13

### Added

- Add a tech news tab.

## [1.2] - 2019-09-22

### Added

- Translate the app into Dutch.

## [1.1] - 2019-09-22

### Added

- Add tabs for the latest news, sports and settings.
- Cache the articles so they show while new ones load.

### Changed

- Open the articles in the main page.
- Target Android 10.

## [1.0] - 2019-07-17

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/nos%2Fv4.0.0...HEAD
[4.0.0]: https://github.com/bplaat/bron/releases/tag/nos%2Fv4.0.0
[3.0.0]: https://github.com/bplaat/bron/tree/dd295d7e88c962628489ffcdd476d0d708095485
[2.2]: https://github.com/bplaat/bron/tree/ce8f82a5b3cdc1bd637d059185a34a49a9e58795
[2.1]: https://github.com/bplaat/bron/tree/b9f034a45160f8ae6483827cbca83e39297a7259
[2.0]: https://github.com/bplaat/bron/tree/cae5923adc4632abc70f074ad77f6fdf2091a2c2
[1.4]: https://github.com/bplaat/bron/tree/5ea045500f15533405dea4ddbd21633ffdcfc442
[1.3]: https://github.com/bplaat/bron/tree/3e5b31571d4b353bc43c7337922a3f123ede62d5
[1.2]: https://github.com/bplaat/bron/tree/77cb5a2aea3efc022850e4ef5227d3cc7d256d05
[1.1]: https://github.com/bplaat/bron/tree/ebbac36c8df4f7b02b99f189a854e1e31f8b6987
[1.0]: https://github.com/bplaat/bron/tree/66bd9644a3bfd5329d6beb45585808ee3befa0b1

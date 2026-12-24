# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Show the catalog tracks of the server, which it only knows from Deezer or Spotify, as not in the library.
- Install updates from Google Play in the app.

### Changed

- Ask to star the GitHub repository instead of rating the app when Google Play didn't install it.

### Fixed

- Sync everything again after the server is restored from a backup, and get your likes, plays and playlists in pages.
- Show times and durations with digits of one width on phones too, so they don't move while playing or seeking.

## [3.0.0] - 2026-12-23

### Added

- Play music in the background with Media3, with a media notification and headset key support.
- Pause the music while a call or another app takes the audio focus.
- Fast scroll with a draggable thumb and an artist letter bubble.
- Show an alert when a new version of the app is available, which opens its GitHub release.
- Follow the app language chosen in the Android system settings.
- Label the icon buttons for screen readers.

### Changed

- Restyle the app with Material 3 colors, shapes, edge-to-edge layout and refined squircle app icon.
- Change the app bar color on scroll and remove the dividers from the music lists.
- Center the playing song when it is off screen and jump to it without animating the list.
- Keep the list in place when clicking on partially visible music.
- Load the covers only from the album art instead of looking them up on Deezer, and decode them at the size they are shown.
- Apply the fast scroll setting directly after closing the settings.
- Limit the width of the settings on large screens.
- Require Android 8.0 or newer.

## [2.11.0] - 2025-06-05

### Added

- Add a monochrome app icon for themed icons.

### Changed

- Use the updated theme styles.
- Use a new app icon with a gradient background and more shadow.
- Move the refresh and settings buttons into an options menu in the app bar.
- Target Android 16.

## [2.10.0] - 2024-02-09

### Changed

- Target Android 14.

### Fixed

- Fix the music permission on Android 13 or newer.

## [2.9] - 2023-08-29

### Changed

- Target Android 13.

### Fixed

- Fix bugs in fetching the album cover images.
- Fix compatibility with Android 12 and newer.

## [2.8] - 2021-11-02

### Added

- Fetch album covers from Deezer for tracks without a local album cover.
- Cache the loaded cover images.

### Changed

- Make the app faster and more efficient.

### Fixed

- Fix flickering while loading the cover images.
- Fix the sections of the fast scroller.

## [2.7] - 2021-11-01

### Added

- Show the album cover of each track.
- Read the artist and album from the music metadata.

### Changed

- Use a new layout with better tablet support.
- Load the cover images in the background.

### Fixed

- Fix duplicated album tiles and bugs in reading the music metadata.

## [2.6] - 2021-08-07

### Added

- Turn on a real shuffle mode by long pressing the shuffle button.
- Go back and forward through the played music by holding the previous and next buttons.

### Changed

- Let previous and next follow the shuffle order while shuffling.

## [2.5] - 2021-05-25

### Added

- Add a setting to enable fast scroll in the display settings group.
- Pause the music when the headphones are disconnected.

### Fixed

- Fix the refresh button starting to play music.

## [2.4] - 2020-12-29

### Changed

- Keep the playing state more consistent.

### Fixed

- Fix bugs with refreshing the music list.
- Fix bugs that happened on configuration changes.
- Fix the names of some language strings.

## [2.3] - 2020-12-27

### Added

- Show a marquee with the info of the playing music.
- Add a fast alphabet scroll bar to the music list.
- Remember the last played music and its position.
- Ask to rate the app with a rating alert.

### Changed

- Animate more parts of the app and refine the UI.
- Sort the music without regard to letter case.

### Fixed

- Fix a crash when no permission was given.

## [2.2] - 2020-11-08

### Added

- Highlight the playing music in the list.
- Add Material Design ripple animations to the icon buttons.

### Changed

- Update the settings page.

### Fixed

- Fix the search input field when the search button was clicked.

## [2.1] - 2020-11-06

### Added

- Add a settings page with a language and theme option.

### Changed

- Redesign the search page on its own screen.
- Require Android 5.0 or newer.

### Fixed

- Fix some dark theme bugs.

## [2.0] - 2020-10-18

### Added

- Add a music search function.

### Fixed

- Fix some bugs.

## [1.7] - 2020-10-18

### Changed

- Load the music without the legacy Android 10 file access.

## [1.6] - 2020-10-16

### Changed

- Target Android 11.

### Fixed

- Fix playing music on Android 10.

## [1.5] - 2020-03-03

### Changed

- Keep the app running in the background when pressing the back button.
- Color the system bars with the app theme.
- Bring back the old launcher icons.

## [1.4] - 2019-12-15

### Added

- Add a dark theme toggle.
- Keep playing with a wake lock while the screen is off.

### Changed

- Restart the playing song when pressing previous after a few seconds.
- Support Android 4.0 or newer and target Android 10.

## [1.3] - 2019-06-16

### Changed

- Use vector icons.

### Fixed

- Fix seeking on Android versions older than 8.0.

## [1.2] - 2019-06-16

### Added

- Add an adaptive app icon with a round variant.

### Changed

- Use new launcher icons.
- Support Android 4.0.3 or newer.

### Fixed

- Update the remaining time while dragging the seek bar.
- Start playing when seeking back or forward while paused.

## [1.1] - 2019-06-11

### Added

- Add a shuffle button and seek back and forward buttons.

### Changed

- Keep playing on screen rotation.

## [1.0] - 2018-11-28

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/bassiemusic-android%2Fv3.0.0...HEAD
[3.0.0]: https://github.com/bplaat/bron/releases/tag/bassiemusic-android%2Fv3.0.0
[2.11.0]: https://github.com/bplaat/bron/tree/7f86d7437f656c9cc9300cf944c4b954e9e15a86
[2.10.0]: https://github.com/bplaat/bron/tree/211b979361a313ccf7126195928c493833351e58
[2.9]: https://github.com/bplaat/bron/tree/5e73c7d2160b40ecd84778cb111b47c7f7e213c7
[2.8]: https://github.com/bplaat/bron/tree/d3605cb9f2374603152e7de786dc0589bf409a6d
[2.7]: https://github.com/bplaat/bron/tree/837ce580dc605f83bf5da83e6c0e7f1c24628aaf
[2.6]: https://github.com/bplaat/bron/tree/bc2cf1fc18f242e09c1b376bc5d7cb76144294c4
[2.5]: https://github.com/bplaat/bron/tree/1e4566a34dec9d34b8b41449767b929dd07c26df
[2.4]: https://github.com/bplaat/bron/tree/c3c8c42f53e5a675d6640fb8da8cf7598128cc0d
[2.3]: https://github.com/bplaat/bron/tree/44b35ebdce181272e62c79dd5cc3740000b191b2
[2.2]: https://github.com/bplaat/bron/tree/cdcf460e41a940db9e246c0387bd950f9392112f
[2.1]: https://github.com/bplaat/bron/tree/6337db137b34374d1953f60b0657f36d28d6a77f
[2.0]: https://github.com/bplaat/bron/tree/1c6c10e04bf148616d4bb939a9fde93f22f4458a
[1.7]: https://github.com/bplaat/bron/tree/56f9597545082f7228ab10f185b0b19c84f59d93
[1.6]: https://github.com/bplaat/bron/tree/cd52f66c6df8931bc6ee8a3ed12a8f15476ec68f
[1.5]: https://github.com/bplaat/bron/tree/8b28dd6d6491f4cd575f1eafbd5b89e09301a724
[1.4]: https://github.com/bplaat/bron/tree/80c88d6609904afc0a59eacdadafbfde4084840f
[1.3]: https://github.com/bplaat/bron/tree/b55538136f4c84637a1ebf21f2f4dca723257a06
[1.2]: https://github.com/bplaat/bron/tree/2cd4b2cdd0577ec9600e82629ad607ab793a26a5
[1.1]: https://github.com/bplaat/bron/tree/fabcb4b402ca243e6f8f9bf8d217139c9b7784c8
[1.0]: https://github.com/bplaat/bron/tree/19a8457f61854b6504207f814731286c6cf981cd

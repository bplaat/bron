# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Add an `api` command that sends requests to the API as an admin, for agents and scripts.
- Add an `import-spotify` command that imports the Spotify data of a user from its zip, folder or files.
- Show the arguments and options of each command with `help <command>`.
- Log in to the server from the desktop app with OIDC in the browser, and see which login methods it has.
- Show photos of artists from Spotify, with the client ID and secret of your Spotify app in `SPOTIFY_CLIENT_ID` and `SPOTIFY_CLIENT_SECRET`.
- Add the albums, EPs and singles of your artists that you don't have yet from Deezer and Spotify with `METADATA_SYNC=true`, as catalog tracks that are shown as not in the library.
- Import your playlists, saved music and streaming history from the data that Spotify gives you in the account settings, music that is not in the library is looked up at Deezer and Spotify and added as catalog tracks.

### Changed

- Use the system font instead of Poppins, like the other apps.

### Fixed

- Sync the desktop and Android apps again after the server is restored from a backup, also when it has changed a lot since then.
- Sync devices without waiting for scans and imports, and get the likes, plays and playlists of a user in pages.
- Skip Dutch name particles like "van der" and "vd" in avatar initials, so Bastiaan van der Plaat gives BP.
- Hand an OIDC login over to the app also when the browser is already logged in.
- Allow a server address without `https://` in the desktop app.
- Show times and durations with digits of one width, so they don't move while playing or seeking.

## [0.2.0] - 2026-12-24

### Added

- Read the artist, album, number and title from the names of files without tags.
- Play tracks gapless.

### Changed

- Give the web and desktop app a new design, with the player in the color of the cover.
- Keep the play queue on each device, instead of continuing it on the others.
- Merge playlists that were changed on two devices, so every added and removed track is kept.
- Only sync the likes and plays of the user itself, admins can't see or change them anymore.

### Fixed

- Go back and forward in the desktop app with the arrows at the top left, the keyboard, a trackpad and the buttons of a mouse.
- Move the window of the macOS app with every empty part of the sidebar and player.
- Only show and play the music of an artist or genre on its page, instead of the whole library.

## [0.1.0] - 2026-12-24

_Initial release_, a rewrite of the Go and Svelte project from 2022 and 2023 that never had a release.

### Added

- Scan a folder with your own MP3, M4A (AAC), Ogg Vorbis, Ogg Opus and WebM Opus files, with their metadata and covers.
- Find new, changed and moved files, so likes and playlists never get lost.
- Add an admin page to start a scan and see the files that could not be read.
- Continue the play queue on every device.
- Log in with OpenID Connect (OIDC).
- Reset a forgotten password by mail, and get a mail when somebody logs in from a new device or country.
- Sync the library, likes, playlists and plays with the desktop and Android apps.
- Add a command to back up the database.
- Add a Docker image.

### Changed

- Rewrite the server in Rust and the web app in Preact.
- Store everything in one SQLite database instead of a MySQL server.
- Use the gradient icon of the Android app.

### Removed

- Remove the downloader for music from Deezer and YouTube.
- Remove editing the artists, albums, genres and tracks, their metadata now always comes from the files.
- Remove the Flutter app and the old macOS, Windows and Linux apps.

[Unreleased]: https://github.com/bplaat/bron/compare/bassiemusic%2Fv0.2.0...HEAD
[0.2.0]: https://github.com/bplaat/bron/compare/bassiemusic%2Fv0.1.0...bassiemusic%2Fv0.2.0
[0.1.0]: https://github.com/bplaat/bron/releases/tag/bassiemusic%2Fv0.1.0

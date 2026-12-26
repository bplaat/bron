# BassieMusic desktop

<div>

<img align="left" src="docs/images/icon.svg" width="96" height="96" />

<br/>

<p>
    A player for the music on your computer and on your own <a href="../../web/bassiemusic">BassieMusic</a> server.
</p>

<br/>

</div>

## Features

- Plays the mp3, m4a, ogg, opus and webm files in your music folder, no account needed
- Gapless playback
- Log in to your BassieMusic server with a password or OIDC in the browser, to see its music, playlists and likes together with your own
- Playlist changes of two devices are merged, so no added track gets lost
- Keep albums, artists, playlists or everything offline, the files are downloaded to your music folder
- Works without a connection, changes are synced later
- Never uploads the music that is only on your computer, or your likes and plays of it
- Never overwrites or deletes files that it did not download itself

## Installation

```sh
cargo install --git https://github.com/bplaat/bron.git bassiemusic-desktop
```

Or build an app bundle on macOS with `bob build --release` in this folder.

## Screenshot

![BassieMusic Screenshot](docs/images/screenshot.png)

## How it works

The app shows the web app of the [server](../../web/bassiemusic/docs/architecture.md) in a webview, and answers its requests in the same process with the shared library of both. There is no server, open port or account on your computer.

On Linux this needs WebKitGTK 4.1. Its audio elements can't ask the app for music, so there they play the files directly, or stream from your server.

The database and covers are in the data folder of the app, and the session of your server is in the keyring of the system. A server needs https, except when it runs on the same computer.

## Development

Use another folder for the data and music, the session of the server is then only kept in memory:

```sh
BASSIEMUSIC_DATA_PATH=/tmp/bassiemusic/data BASSIEMUSIC_MUSIC_PATH=/tmp/bassiemusic/music cargo run -p bassiemusic-desktop
```

## macOS Entitlements

The `com.apple.security.app-sandbox` entitlement is not used because files need to be read from and written to a music folder that the user chooses.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.

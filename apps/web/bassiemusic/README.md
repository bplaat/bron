# BassieMusic

<div>
<img align="left" src="web/public/assets/icon-192x192.png" width="96" height="96" />
<br/>
<p>
    A self-hosted music server for your own music files, with web, desktop and Android apps.
</p>
<br/>
</div>

## Features

- Simple self-hosted in lightweight Docker container, with one SQLite database
- Plays MP3, M4A (AAC), Ogg Vorbis, Ogg Opus and WebM Opus files with all their metadata
- Gapless playback, so live albums and mixes play without a pause between the tracks
- Files are always streamed as they are and are never transcoded or changed
- Fast incremental scanner that finds new, changed and moved files, so likes and playlists never get lost
- Artists, albums, tracks and genres with covers from the files or their folders, search and sorting
- Photos of artists, and their albums, EPs and singles that you don't have yet, from Deezer and Spotify
- Likes, private and public playlists and play history, the same on every device
- Seed your library with your playlists, saved music and streaming history from the data that Spotify gives you
- Reads the names of files without tags, like `Artist - Title.mp3`
- Multiple users support with user management
- Email and password and/or OpenID Connect (OIDC) login
- Works offline with the desktop and [Android](../../android/bassiemusic) app, which download music and sync

See the [architecture](docs/architecture.md) for how the scanner, covers and sync work, and
[openapi.yaml](openapi.yaml) for the API. The library is a [crate](shared) of its own, which the desktop app
also uses.

## Install with Docker

Every release publishes the `ghcr.io/bplaat/bassiemusic:<version>` and `ghcr.io/bplaat/bassiemusic:latest`
images on the [GitHub Container Registry](https://github.com/bplaat/bron/pkgs/container/bassiemusic). Mount
your music folder read-only at `/music` and a volume for the database and covers at `/data`:

```sh
docker run -d --name bassiemusic -p 8080:8080 \
    -e ADMIN_EMAIL=admin@example.com -e ADMIN_PASSWORD=change-me \
    -v /path/to/music:/music:ro -v bassiemusic:/data \
    ghcr.io/bplaat/bassiemusic:latest
```

Then open <http://localhost:8080/> and log in with the admin account.

Example command to build the Docker image locally (from the root of the repository):

```sh
docker build --platform linux/amd64,linux/arm64 --tag ghcr.io/bplaat/bassiemusic:latest --file apps/web/bassiemusic/Dockerfile .
```

## Settings

BassieMusic is configured with environment variables, or an `.env` file in the working directory:

| Variable                | Default             | Description                                                                             |
| ----------------------- | ------------------- | --------------------------------------------------------------------------------------- |
| `MUSIC_PATH`            | `music`             | Folder with your music, `/music` in the Docker image                                    |
| `DATA_PATH`             | `.`                 | Folder for the database and covers, `/data` in the Docker image                         |
| `SCAN_INTERVAL`         | `5`                 | Minutes between scans of the music folder, `0` to only scan at the start and on request |
| `SERVER_PORT`           | `8080`              | HTTP port                                                                               |
| `SERVER_ORIGIN`         |                     | Public origin, e.g. `https://music.example.com`, needed for OIDC and mail               |
| `ADMIN_EMAIL`           | `admin@example.com` | Email of the admin that is created on the first start                                   |
| `ADMIN_PASSWORD`        | `Password123!`      | Password of that admin, change it after the first login when you don't set it           |
| `TRUSTED_PROXIES`       |                     | Comma separated IP addresses of your reverse proxies                                    |
| `SPOTIFY_CLIENT_ID`     |                     | Client ID of your app at Spotify, to show photos of artists                             |
| `SPOTIFY_CLIENT_SECRET` |                     | Client secret of that app                                                               |
| `METADATA_SYNC`         | `false`             | Also look up the photos and releases of the artists at Deezer and Spotify               |

Artists get the image in their folder, else their photo from Spotify or Deezer, else the cover of their newest
album. For the photos of Spotify, create an app at the [Spotify developer dashboard](https://developer.spotify.com/dashboard)
and set its client ID and secret. Each artist is looked up once after a scan, artists without a photo again
after 30 days. Only the server looks up metadata, the desktop and Android apps get the photos and catalog tracks
from it.

Admins can also start a scan and see the files that could not be read in the web app. Tracks of which the
file is gone are hidden, and come back with their likes and plays when the file does. The scanner
also runs from the command line, see below.

## Metadata sync

With `METADATA_SYNC=true` the server also looks up the albums, EPs and singles of the artists of your albums
at [Deezer](https://developers.deezer.com/api), which needs no account, and at Spotify for the artists that
Deezer doesn't know. The tracks that you don't have are added as catalog tracks without a file. They are shown
in all the apps as not in the library and can't be played, but can be liked and put in playlists. Each artist
is looked up again every 7 days, to find the new releases. The first sync of a large library can take hours,
as the catalogs only allow a few requests per second.

A file with the same tags as a catalog track takes its place, and so does another version of it in the same
album, like `Title (Live)`, with its likes and places in playlists. The id of a track at Deezer or Spotify is
in its `DEEZER_TRACK_ID` or `SPOTIFY_TRACK_ID` tag. Admins can forget all the catalog tracks in the web app.

## Import from Spotify

Each user can import their own data of Spotify in the account settings of the web app, and admins can import
it for a user with the `import-spotify` command. Request it under
"Download your data" in the privacy settings of your Spotify account, unzip the files that Spotify emails
and choose them all; the files that can't be imported are skipped:

- `Playlist1.json`: playlists, which are added as private playlists with the same name
- `YourLibrary.json`: saved tracks, albums and followed artists, which are liked
- `StreamingHistory_music_*.json` of the account data, or `Streaming_History_Audio_*.json` of the extended
  streaming history: plays of at least half of the track, or of 4 minutes

The music is found by artist and title, versions like `- Remastered` don't matter, or by the
`SPOTIFY_TRACK_ID` tag. Music that is not in the library is not skipped: the metadata sync looks it up at
Deezer, when `METADATA_SYNC` is on, and at Spotify, when its credentials are set. It adds the albums, and all
the releases of followed artists, as catalog tracks, and then likes them, puts them in their place in the
playlists and adds their plays. So you can seed BassieMusic with your Spotify data, and the music-dl job
can download what you listen to. What the catalogs don't know is looked up again after 30 days. Importing the
files again adds nothing twice, but a playlist gets the tracks that are new in it.

## Backup

The `backup` command writes a consistent copy of the database, also while the server is running. The path
must not exist yet:

```sh
docker exec bassiemusic /app/bassiemusic backup /data/backup.db
```

To restore it, stop the server, replace `database.db` in `DATA_PATH` with the copy, delete `database.db-wal` and
`database.db-shm` and start the server again. The covers are not in the database, a full scan makes them again. The
copy has its own database id, so the desktop and Android apps see the restore and sync everything again.
Back up your music folder separately.

## Command line

`bassiemusic help` lists the commands and `bassiemusic help <command>` shows the arguments and options of
a command. Without a command it runs `serve`, which starts the server. All commands run next to the server,
with the same database and settings:

| Command                                 | Description                                                                 |
| --------------------------------------- | --------------------------------------------------------------------------- |
| `serve`                                 | Start the server, which scans and syncs the metadata in the background      |
| `scan [--full]`                         | Scan the music folder now, `--full` reads all the metadata and covers again |
| `backup <path>`                         | Write a consistent copy of the database, see [Backup](#backup)              |
| `import-spotify <path> --email <email>` | Import the Spotify zip, its folder or one of its files for a user           |
| `api <method> <path> [<body>]`          | Send a request to the API as an admin and print the JSON of the response    |
| `version`                               | Print the version                                                           |

The Docker image has no shell, it only has the `bassiemusic` binary. Run the commands with `docker exec`, and
put the files that a command reads in the data or music volume, or pipe them to `api` with `-`:

```sh
docker exec bassiemusic /app/bassiemusic help
docker exec bassiemusic /app/bassiemusic scan --full
docker exec bassiemusic /app/bassiemusic import-spotify /data/my_spotify_data.zip --email user@example.com
```

The queued items of `import-spotify` are looked up by the server after its next scan, so within
`SCAN_INTERVAL` minutes.

The `api` command sends a request to the API as an admin, so agents and scripts can do everything
the admin pages can. The endpoints are described in [openapi.yaml](openapi.yaml). The request uses a session of
the first admin, or of the admin of `--as <email>`, that is removed afterwards. A body of `@<file>`
is read from that file and `-` from stdin. The command fails when the response is an error. Requests that
start work in the background, like `POST /api/library/scan`, are cut off when the command ends, use `scan`
for that. Some examples:

```sh
# The counts of the library and the files that could not be read
docker exec bassiemusic /app/bassiemusic api GET /api/library
# Users
docker exec bassiemusic /app/bassiemusic api GET /api/users
docker exec bassiemusic /app/bassiemusic api POST /api/users \
    '{"firstName":"Jane","lastName":"Doe","email":"jane@example.com","password":"Secret123!","role":"normal"}'
docker exec bassiemusic /app/bassiemusic api DELETE /api/users/<user-id>
# Forget the tracks of which the file is gone, or the catalog tracks
docker exec bassiemusic /app/bassiemusic api DELETE /api/library/missing
docker exec bassiemusic /app/bassiemusic api DELETE /api/library/catalog
# How many imported items of a user are still looked up
docker exec bassiemusic /app/bassiemusic api GET /api/users/<user-id>/spotify-import
```

## Login methods

`AUTH_METHODS` is a comma separated list of login methods: `password` (default), `oidc` or
`password,oidc`. OIDC login uses the Authorization Code flow with PKCE and a confidential client, and
needs these environment variables:

- `SERVER_ORIGIN`: public origin of BassieMusic, e.g. `https://music.example.com`
- `OIDC_ISSUER`: issuer URL of the provider, e.g. `https://auth.example.com/application/o/bassiemusic/`
- `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET`: the client credentials
- `OIDC_NAME`: provider name on the login button (default `SSO`)
- `OIDC_ADMIN_GROUP`: provider group whose members are admins, e.g. `admins` (default unset)

On first OIDC login an account is linked by its email, so the seeded `ADMIN_EMAIL` account becomes
the OIDC admin. Other identities get a new account on first login, so access is managed in the
provider. Without password login the seeded admin only gets a password when `ADMIN_PASSWORD`
is set. Linking and registering require the provider to mark the email as verified. Accounts
created without a password can only log in with OIDC.

When `OIDC_ADMIN_GROUP` is set, every OIDC login sets the role from the `groups` claim: members of
the group become admin, others become normal users and lose their sessions when demoted. The roles
of linked users can then only be changed in the provider. When the provider sends no `groups` claim
the role is left unchanged. The group name must match exactly, otherwise every admin is demoted.
Set `ADMIN_SEED=false` to skip creating the `ADMIN_EMAIL` admin account on first start, so all
admins come from the group.

The Android app logs in with OIDC in the browser and needs no extra provider settings. It starts the
login with a PKCE style `appChallenge`, the callback page hands the finished login over to the app
with a one-time `appCode`, and the app collects it with its code verifier within 5 minutes. Another
app that catches the link to the app can't collect the login without that verifier.

The desktop app also logs in with OIDC in the browser: it waits for the login on a port of
`127.0.0.1` that it gives as `appPort`, and the callback page hands the login over to
`http://127.0.0.1:{appPort}/oidc`. It collects the login with its code verifier like the Android app.

In [Authentik](https://goauthentik.io/) create an OAuth2/OpenID Provider with client type
_Confidential_, redirect URI `{SERVER_ORIGIN}/auth/callback` and the `openid`, `email` and `profile`
scopes. The default email scope mapping returns `email_verified: false`, so use a mapping that returns
`email_verified: true`, and only when users can't change their own email. The default profile scope
mapping already sends the `groups` claim.

## Mail and password reset

BassieMusic can mail its users with the [Resend](https://resend.com/) API or an SMTP server, for alerts and password resets. Mail needs
`SERVER_ORIGIN` for its links, and is off until these environment variables are set:

- `MAIL_FROM`: sender address, e.g. `music@example.com`
- `RESEND_API_KEY`: API key of Resend, `MAIL_FROM` must be on a domain verified in Resend
- `SMTP_HOST`: SMTP server, set either this or `RESEND_API_KEY`
- `SMTP_SECURITY`: `starttls` (default), `tls` or `none`. `none` is only for a relay on the same host or network
- `SMTP_PORT`: SMTP port (default `587` for `starttls`, `465` for `tls` and `25` for `none`)
- `SMTP_USERNAME` and `SMTP_PASSWORD`: login of the SMTP server, needs `starttls` or `tls`

Users get a mail when somebody logs in from a new device or country.

Users can then also reset their password by mail, set `PASSWORD_RESET=false` to turn that off. A reset link
is valid for 1 hour, works once and ends all sessions of the user. Users who only log in with OIDC get no
link. Users need their current password to change their email.

## IP Geolocation Database

BassieMusic resolves visitor IPs to city/country with a local [DB-IP City Lite](https://db-ip.com/db/download/ip-to-city-lite) database. On first startup it downloads the current month's database to `DATA_PATH`; if that fails, sessions are saved without an IP location.

When BassieMusic runs behind a reverse proxy, set `TRUSTED_PROXIES` to a comma-separated list of
proxy IP addresses. Forwarded client IP headers are ignored unless the direct connection comes from
one of these addresses.

## License

Copyright © 2022-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.

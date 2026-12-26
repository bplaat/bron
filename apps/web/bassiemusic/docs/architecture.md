# Architecture

BassieMusic has one API, described in [openapi.yaml](../openapi.yaml), and three clients that follow the rules on this page.

- **Shared library**: the crate in [bassiemusic-shared](../../bassiemusic-shared). It reads the files, scans a music folder, keeps the library in SQLite, and matches and merges music. The server and desktop app are built on it.
- **Server**: the binary in this folder. It adds users, logins, the API and the web app to the shared library.
- **Web app**: the Preact app in [web](../web). It has no music of its own and shows the library of the API it gets.
- **Desktop app**: [apps/desktop/bassiemusic](../../../desktop/bassiemusic) shows the web app in a webview and answers its requests in the same process with the shared library. It has no server, port, users or sessions. It has a local music folder and can log in to a server.
- **Android app**: [apps/android/bassiemusic](../../../android/bassiemusic) is a native app with the MediaStore as local library, and can log in to a server.

## Music files

- Supported are MP3, M4A (AAC), Ogg Vorbis, Ogg Opus and WebM with Opus. Other files are ignored. A file with one of their extensions but another codec, or a WebM with video, is reported as an error of the scan.
- Files are always served as they are and are never transcoded. Clients stream them with HTTP ranges.
- The server never writes to the music folder.
- The library comes from the tags, or from the file name when a file has none, so there is no editing in the app.

## Library

- An **artist** is identified by its name.
- An **album** is identified by its first album artist and title. Without an album artist this is the first artist of the track, or "Various Artists" when the file has the compilation flag.
- A **track** always has an album. Without an album tag its album is the name of its folder. Without a title and artist tag these come from the [file name](#file-names). Without any artist it is "Unknown Artist", so those files are one album per folder.
- Ids are random and never change. A file that moves or gets other tags keeps its id, so likes, plays and playlists stay. When all the tracks of an album or artist go to another one, like after correcting its name, the likes go with them.

### File names

The name of a file is only read when it has no title and no artist tag. Nothing is ever written to the file. The extension and a YouTube id at the end, like ` [K1ZAX8ZC1SQ]`, are left out first. The name is then split on `-`, with a normal or en dash and spaces on both sides:

- `Artist - Title`
- `Artist - Album - 01 - Title`, where the number can also be `1-01` with a disc
- `01 - Title` and `01. Title`

In every other form the whole name is the title, as it is not sure what the parts are. A tag that is there always wins from the file name.

### Identity

The `identity` of a row matches the same music in different places. It is made by:

1. Changing each part to lowercase and keeping only its letters and digits of all languages (`Alphabetic` or `Numeric` in Unicode). A part without any letters or digits is kept as it is.
2. Joining the parts with `|`:
    - artist: `name`
    - album: `album artist|album title`
    - track: `album artist|album title|disc|track|title`, with disc 1 when it is unknown and track 0 when it is unknown

Two tracks are the same when their identities are equal and their durations differ at most 3 seconds.

### Scanning

1. Walk the music folder and compare the path, size and modified time of each file with its row. Symbolic links are followed, but never twice to the same folder. Names starting with a dot are skipped.
2. Read the metadata of only the new and changed files.
3. A row without a file is matched to a new file with the same identity and duration. It keeps its id and gets the new path.
4. The remaining rows without a file become missing. They are hidden from lists, but keep their user data until an admin forgets them. When the whole folder is gone or empty nothing becomes missing, and neither do the files in a folder that can not be read.
5. Albums, artists and genres without tracks are deleted.

Tracks are added at the time of the scan. Only the first scan uses the modified time of the files, so that not everything is new.

A file that changes while it is read is still being copied, and is left for the next scan. A file that can not be read is reported and keeps its row.

The scan runs at the start, when an admin asks for it and every few minutes. Step 1 only reads the folders, so it is cheap.

### Covers

The cover of an album is `cover`, `folder` or `front` with `.jpg`, `.jpeg`, `.png` or `.webp` in the folder of its tracks, otherwise the picture in the first track that has one. The cover of an artist is `artist` with the same extensions in the parent folder of an album, otherwise the cover of the newest album. The id of a cover is the SHA-256 hash of the image. The originals and thumbnails are kept in the data folder.

## Media urls

Audio and image elements can not send an `Authorization` header. The media routes therefore also accept the token of `GET /api/media-token` as `?token=`. It is an HMAC over the session id and an expiry date, so it ends with the session and gives access to nothing else. The expiry date is one to two weeks ahead and rounded to whole weeks, so that the urls stay the same for the cache of the browser.

## Playback

Media elements always leave a gap between two tracks, in WebKit up to a third of a second. So the web and desktop app decode a track completely, and start the next one with Web Audio at the exact sample where the current one ends. The next track is prepared 30 seconds before that.

A media element plays the track instead when it is longer than 10 minutes, as decoded music needs a lot of memory, when it is not decoded within half a second, or on a phone, where only media elements keep playing in the background. While decoded music plays, a silent media element keeps the media keys and controls of the system working.

The Android app uses ExoPlayer, which plays tracks of the same audio format gapless by itself.

The player and the row of the playing track get the main hue of the cover: the average of a small copy of it, where colorful pixels count more than grey ones. The theme sets the lightness, so text stays readable in the light and dark theme. The player of the Android app does the same.

## Sync

There is one revision counter in the database. Each change gives the row the next value, in the same transaction. A client gives the highest revision it has seen as cursor and gets everything after it, in pages for the library. Deleted rows are tombstones in `deletions`. A cursor that is higher than the counter comes from before a restored backup, and starts again at 0.

- **Library**: `GET /api/sync/library`, only from the server to the client. Artists and albums are always sent before or together with the tracks that need them.
- **Likes**: `POST /api/users/{userId}/sync`, both ways. The newest `updatedAt` wins.
- **Playlists**: with the same request, and [merged](#merging-playlists).
- **Plays**: only added. Clients make the id, so sending one again changes nothing.

What is playing, the queue, shuffle and repeat belong to one app on one device and are never synced.

A track counts as played when half of it or four minutes are really listened.

Clients keep changes marked as dirty until the server accepted them, so everything works offline.

### Merging playlists

A client sends the tracks of a changed playlist with `baseTrackIds`, the tracks it last got from the server. The server compares both with its own list, so that changes of two devices are both kept:

1. A track that one side removed since the base is removed.
2. A track that one side added since the base is added, behind the track that it followed on that side.
3. The order is that of the side with the newest `updatedAt`, just like the name and whether it is public.

A track can be in a playlist more than once, then its first place is compared with the first place on the other side, and so on. A deleted playlist stays deleted. The client gets the merged playlist back in the same answer.

### Shared test cases

The rules for [file names](#file-names), [identities](#identity), search texts and merging playlists are also in the JSON files in [shared/tests](../../bassiemusic-shared/tests). The tests of the shared library and the Android app both use them.

### Local and server music

- A local file with the same identity and duration as a server track is the same track: it is shown once, has the id of the server and plays the local file.
- Local tracks that are not on the server are only visible in the app itself. They are never uploaded, and are left out of synced likes, plays and playlists. In the app they keep their place in a playlist that is changed on the server.
- After logging out the server tracks disappear, the local and downloaded files stay.

### Offline music

- The user can keep an album, artist, playlist or the whole library offline. New music in it is downloaded with the next sync.
- A file is downloaded to `fileName` of the track, directly in the music folder that the app plays: `Artist/Album/Artist - Album - 01 - Title.m4a`, with the extension of the original file. The number is `1-01` when the album has more than one disc, and is left out when it is unknown. Clients check that this path stays inside the music folder and is valid on every system.
- It is written to a hidden `.part` file next to it first, continued with a range request with `If-Range`, and renamed when the size is right.
- An existing file is never overwritten. When it is not the same track, the new file gets ` (2)` behind its name.
- Apps only delete files that they downloaded themselves and that were not changed since then.

<a href="../README.md">&lt;&lt; Go back to the README</a>

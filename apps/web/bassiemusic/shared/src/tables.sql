-- MARK: Library
-- Every synced row has the value the revision counter had at its last change, see docs/architecture.md
CREATE TABLE settings(
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

INSERT INTO settings (key, value) VALUES ('revision', '0');

CREATE TABLE artists(
    id BLOB PRIMARY KEY,
    identity TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    sort_name TEXT NOT NULL,
    musicbrainz_id TEXT,
    cover_id TEXT,
    search TEXT NOT NULL,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX artists_sort_name ON artists(sort_name);
CREATE INDEX artists_revision ON artists(revision);

CREATE TABLE albums(
    id BLOB PRIMARY KEY,
    identity TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    sort_title TEXT NOT NULL,
    artist TEXT NOT NULL,
    -- The sort name of the first artist, date and sort title, so that sorting on artist needs one index
    sort_artist TEXT NOT NULL,
    kind INTEGER NOT NULL,
    date TEXT,
    year INTEGER,
    compilation INTEGER NOT NULL,
    label TEXT,
    copyright TEXT,
    musicbrainz_id TEXT,
    cover_id TEXT,
    search TEXT NOT NULL,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX albums_sort_title ON albums(sort_title);
CREATE UNIQUE INDEX albums_sort_artist ON albums(sort_artist, id);
CREATE INDEX albums_revision ON albums(revision);

CREATE TABLE album_artists(
    album_id BLOB NOT NULL,
    artist_id BLOB NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (album_id, artist_id),
    FOREIGN KEY (album_id) REFERENCES albums(id) ON DELETE CASCADE ON UPDATE CASCADE,
    FOREIGN KEY (artist_id) REFERENCES artists(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX album_artists_artist_id ON album_artists(artist_id);

CREATE TABLE genres(
    id BLOB PRIMARY KEY,
    identity TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE tracks(
    id BLOB PRIMARY KEY,
    album_id BLOB NOT NULL,
    identity TEXT NOT NULL,
    title TEXT NOT NULL,
    sort_title TEXT NOT NULL,
    artist TEXT NOT NULL,
    disc INTEGER NOT NULL,
    disc_total INTEGER,
    track INTEGER NOT NULL,
    track_total INTEGER,
    duration_ms INTEGER NOT NULL,
    codec INTEGER NOT NULL,
    bitrate INTEGER,
    sample_rate INTEGER,
    channels INTEGER,
    explicit INTEGER,
    -- The picture in the file
    cover_id TEXT,
    -- The file relative to the music folder, null when it is only on the connected server
    path TEXT UNIQUE,
    size INTEGER NOT NULL,
    -- Modified time of the file in milliseconds
    modified_at INTEGER NOT NULL,
    -- Set when the file is gone, so likes, plays and playlists survive an unmounted drive
    missing_at INTEGER,
    -- Only used by the desktop app: on the connected server, and downloaded from it by the app
    remote INTEGER NOT NULL,
    downloaded INTEGER NOT NULL,
    search TEXT NOT NULL,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    -- All the other metadata of the file as a TrackMetadata JSON object, last because it can be large
    metadata TEXT NOT NULL,
    FOREIGN KEY (album_id) REFERENCES albums(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX tracks_album_id ON tracks(album_id, disc, track);
CREATE INDEX tracks_identity ON tracks(identity);
CREATE INDEX tracks_sort_title ON tracks(sort_title);
CREATE INDEX tracks_created_at ON tracks(created_at);
CREATE INDEX tracks_missing_at ON tracks(missing_at) WHERE missing_at IS NOT NULL;
CREATE INDEX tracks_revision ON tracks(revision);

CREATE TABLE track_artists(
    track_id BLOB NOT NULL,
    artist_id BLOB NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (track_id, artist_id),
    FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE ON UPDATE CASCADE,
    FOREIGN KEY (artist_id) REFERENCES artists(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX track_artists_artist_id ON track_artists(artist_id);

CREATE TABLE track_genres(
    track_id BLOB NOT NULL,
    genre_id BLOB NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (track_id, genre_id),
    FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE ON UPDATE CASCADE,
    FOREIGN KEY (genre_id) REFERENCES genres(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX track_genres_genre_id ON track_genres(genre_id);

-- The image files in the music folder that can be a cover, so that they are only read when they change
CREATE TABLE images(
    path TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    modified_at INTEGER NOT NULL,
    -- Null when the image can not be used
    cover_id TEXT
) STRICT;

-- MARK: User data
-- The server has tables for the users, the desktop app has only one user with an empty id
CREATE TABLE likes(
    user_id BLOB NOT NULL,
    item_type INTEGER NOT NULL,
    item_id BLOB NOT NULL,
    -- Unlikes are kept, so they sync to the other clients
    liked INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, item_type, item_id)
) STRICT;

CREATE INDEX likes_item_id ON likes(item_type, item_id);
CREATE INDEX likes_revision ON likes(user_id, revision);

CREATE TABLE plays(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    track_id BLOB NOT NULL,
    played_at INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX plays_user_id ON plays(user_id, played_at);
CREATE INDEX plays_track_id ON plays(track_id, user_id);
CREATE INDEX plays_revision ON plays(user_id, revision);

CREATE TABLE playlists(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    name TEXT NOT NULL,
    public INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX playlists_user_id ON playlists(user_id, revision);

CREATE TABLE playlist_tracks(
    playlist_id BLOB NOT NULL,
    position INTEGER NOT NULL,
    track_id BLOB NOT NULL,
    PRIMARY KEY (playlist_id, position),
    FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE,
    FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX playlist_tracks_track_id ON playlist_tracks(track_id);

-- Tombstones of deleted rows, user_id is null for the library
CREATE TABLE deletions(
    id BLOB PRIMARY KEY,
    user_id BLOB,
    item_type INTEGER NOT NULL,
    revision INTEGER NOT NULL
) STRICT;

CREATE INDEX deletions_revision ON deletions(revision);

-- What the desktop app keeps offline
CREATE TABLE pins(
    item_type INTEGER NOT NULL,
    item_id BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (item_type, item_id)
) STRICT;

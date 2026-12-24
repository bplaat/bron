-- The tables of the desktop app, next to those of the shared library

-- What the server tells about its files, as the row of a track can be about a local file
CREATE TABLE remote_files(
    track_id BLOB PRIMARY KEY,
    file_name TEXT NOT NULL,
    size INTEGER NOT NULL,
    FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

-- The tracks of the playlists as the server last sent them, to see what changed since then
CREATE TABLE remote_playlists(
    playlist_id BLOB PRIMARY KEY,
    -- JSON array
    track_ids TEXT NOT NULL,
    FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE
) STRICT;

-- The files that are partly downloaded, with the version of the file on the server
CREATE TABLE parts(
    track_id BLOB PRIMARY KEY,
    path TEXT NOT NULL,
    etag TEXT
) STRICT;

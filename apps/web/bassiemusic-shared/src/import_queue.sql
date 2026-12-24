-- The items of the imports of the users that are not in the library yet. The metadata sync looks
-- them up in the catalogs, adds them as catalog tracks and then does the action. The items of a
-- playlist stay with the track that they became, so the next ones go after it.
CREATE TABLE import_queue(
    id INTEGER PRIMARY KEY,
    user_id BLOB NOT NULL,
    -- Unique for the user, so importing a file again adds nothing
    key TEXT NOT NULL,
    -- like, playlist or play
    action TEXT NOT NULL,
    item_type INTEGER NOT NULL,
    -- The same for all the items that are the same music, so it is looked up once
    lookup TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    -- Of the track or album, or the name of the artist
    title TEXT NOT NULL,
    spotify_id TEXT,
    playlist_id BLOB,
    position INTEGER,
    played_at INTEGER,
    ms_played INTEGER,
    -- The track, album or artist that it became
    item_id BLOB,
    checked_at INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (user_id, key),
    FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX import_queue_lookup ON import_queue(lookup, item_id);
CREATE INDEX import_queue_playlist_id ON import_queue(playlist_id, position);

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.File;
import java.io.IOException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.UUID;
import java.util.function.Function;
import java.util.stream.Collectors;
import java.util.stream.Stream;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import android.net.Uri;

import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.models.AlbumInfo;
import nl.plaatsoft.bassiemusic.models.ArtistInfo;
import nl.plaatsoft.bassiemusic.models.Download;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.ServerTrack;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.models.UserData;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/**
 * A copy of the library of the server and the data of the user, so everything works offline. Changes of the user are
 * dirty until the server accepted them.
 */
public class Database extends SQLiteOpenHelper {
    /** What the server has to know, with the answer it is cleared again */
    public record
        UserChanges(JSONObject body, List<ContentValues> likes, List<ContentValues> playlists, List<String> playIds) {
        /** Whether there are more plays to send */
        public boolean hasMore() {
            return playIds.size() == MAX_SENT_PLAYS;
        }
    }

    /** The file of a track on the server, with the path to save it at */
    public record ServerFile(String fileName, long size) {}

    private static final int VERSION = 4;
    private static final int MAX_PLAYED_TRACKS = 200;
    // The parameters of a query are limited, and so is the size of a request
    private static final int MAX_SENT_PLAYS = 1000;
    // The most changes that the server sends in one answer
    private static final int PAGE_SIZE = 1000;
    private static final String PLAYLIST_COLUMNS = "id, name, public, track_ids, created_at, updated_at";
    private static final String LIBRARY_CURSOR = "library_cursor";
    private static final String USER_CURSOR = "user_cursor";

    private static @Nullable Database instance;

    // In the folder that is not backed up, because everything in it comes from the server or belongs to this device
    private Database(Context context) {
        super(context, new File(context.getNoBackupFilesDir(), "server.db").getPath(), null, VERSION);
        setWriteAheadLoggingEnabled(true);
    }

    public static synchronized Database getInstance(Context context) {
        if (instance == null)
            instance = new Database(context.getApplicationContext());
        return instance;
    }

    @Override
    public void onCreate(SQLiteDatabase db) {
        for (var sql : List.of("CREATE TABLE cursors (name TEXT PRIMARY KEY, value INTEGER NOT NULL, database_id TEXT)",
                 "CREATE TABLE artists (id TEXT PRIMARY KEY, name TEXT NOT NULL, cover_id TEXT)",
                 "CREATE TABLE albums (id TEXT PRIMARY KEY, identity TEXT NOT NULL, title TEXT NOT NULL,"
                     + " artist TEXT NOT NULL, artist_ids TEXT NOT NULL, year INTEGER NOT NULL DEFAULT 0, cover_id "
                     + "TEXT)",
                 "CREATE TABLE tracks (id TEXT PRIMARY KEY, identity TEXT NOT NULL, album_id TEXT NOT NULL,"
                     + " title TEXT NOT NULL, artist TEXT NOT NULL, disc INTEGER NOT NULL, position INTEGER NOT NULL,"
                     + " duration INTEGER NOT NULL, cover_id TEXT, file_name TEXT NOT NULL, size INTEGER NOT NULL,"
                     + " available INTEGER NOT NULL, catalog INTEGER NOT NULL DEFAULT 0)",
                 "CREATE TABLE likes (item_id TEXT PRIMARY KEY, item_type TEXT NOT NULL, liked INTEGER NOT NULL,"
                     + " updated_at TEXT NOT NULL, dirty INTEGER NOT NULL DEFAULT 0)",
                 "CREATE TABLE playlists (id TEXT PRIMARY KEY, name TEXT NOT NULL, public INTEGER NOT NULL,"
                     + " track_ids TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,"
                     + " deleted INTEGER NOT NULL DEFAULT 0, dirty INTEGER NOT NULL DEFAULT 0,"
                     // The tracks that the server last sent, to see what changed since then
                     + " base_track_ids TEXT NOT NULL DEFAULT '')",
                 "CREATE TABLE plays (id TEXT PRIMARY KEY, track_id TEXT NOT NULL, played_at TEXT NOT NULL,"
                     + " dirty INTEGER NOT NULL DEFAULT 0)",
                 "CREATE INDEX plays_played_at ON plays (played_at)", "CREATE INDEX plays_dirty ON plays (dirty)",
                 "CREATE TABLE pins (queue_id TEXT PRIMARY KEY)",
                 // Stays after logging out, because the files stay too
                 "CREATE TABLE downloads (track_id TEXT PRIMARY KEY, uri TEXT NOT NULL, path TEXT NOT NULL,"
                     + " size INTEGER NOT NULL, modified_at INTEGER NOT NULL)",
                 "CREATE TABLE account (server_url TEXT NOT NULL, user_id TEXT NOT NULL)"))
            db.execSQL(sql);
    }

    @Override
    public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {
        if (oldVersion < 2) {
            db.execSQL("ALTER TABLE playlists ADD COLUMN base_track_ids TEXT NOT NULL DEFAULT ''");
            db.execSQL("UPDATE playlists SET base_track_ids = track_ids WHERE dirty = 0");
        }
        if (oldVersion < 3)
            db.execSQL("ALTER TABLE tracks ADD COLUMN catalog INTEGER NOT NULL DEFAULT 0");
        if (oldVersion < 4)
            db.execSQL("ALTER TABLE cursors ADD COLUMN database_id TEXT");
    }

    private void inTransaction(Runnable runnable) {
        var db = getWritableDatabase();
        db.beginTransactionNonExclusive();
        try {
            runnable.run();
            db.setTransactionSuccessful();
        } finally {
            db.endTransaction();
        }
    }

    private <T> List<T> query(String sql, Function<Cursor, T> read, String... args) {
        try (var cursor = getReadableDatabase().rawQuery(sql, args)) {
            var rows = new ArrayList<T>(cursor.getCount());
            while (cursor.moveToNext())
                rows.add(read.apply(cursor));
            return rows;
        }
    }

    private void put(String table, ContentValues values) {
        getWritableDatabase().insertWithOnConflict(table, null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    private long getCursor(String name) {
        return query("SELECT value FROM cursors WHERE name = ?", cursor -> cursor.getLong(0), name)
            .stream()
            .findFirst()
            .orElse(0L);
    }

    private @Nullable String getDatabaseId(String name) {
        return query("SELECT database_id FROM cursors WHERE name = ?", cursor -> cursor.getString(0), name)
            .stream()
            .findFirst()
            .orElse(null);
    }

    // The server starts again after it lost changes, like when it is restored from a backup
    private boolean isRestarted(String name, SyncReader page) {
        var databaseId = getDatabaseId(name);
        return page.cursor < getCursor(name)
            || (databaseId != null && page.databaseId != null && !databaseId.equals(page.databaseId));
    }

    private void setCursor(String name, SyncReader page) {
        var values = new ContentValues();
        values.put("name", name);
        values.put("value", page.cursor);
        values.put("database_id", page.databaseId);
        put("cursors", values);
    }

    /** Deletes everything of the old account when it is another one */
    public void setAccount(Session.@Nullable Login login) {
        inTransaction(() -> {
            if (login != null
                && !query("SELECT 1 FROM account WHERE server_url = ? AND user_id = ?",
                    cursor -> true, login.serverUrl(), login.userId())
                    .isEmpty())
                return;
            clearLibrary();
            for (var table : List.of("likes", "playlists", "plays", "pins", "cursors", "account"))
                getWritableDatabase().delete(table, null, null);
            if (login != null) {
                var values = new ContentValues();
                values.put("server_url", login.serverUrl());
                values.put("user_id", login.userId());
                put("account", values);
            }
        });
    }

    private void clearLibrary() {
        for (var table : List.of("artists", "albums", "tracks"))
            getWritableDatabase().delete(table, null, null);
    }

    // MARK: Library
    public long getLibraryCursor() {
        return getCursor(LIBRARY_CURSOR);
    }

    /** The path of the next page of the library */
    public String getLibraryPath() {
        var databaseId = getDatabaseId(LIBRARY_CURSOR);
        return "/api/sync/library?cursor=" + getLibraryCursor() + "&limit=" + PAGE_SIZE
            + (databaseId != null ? "&databaseId=" + databaseId : "");
    }

    /** Saves one page of the library, returns whether there are more */
    public boolean applyLibraryPage(byte[] data) throws IOException {
        var page = new SyncReader.LibraryPage(data);
        inTransaction(() -> {
            if (isRestarted(LIBRARY_CURSOR, page))
                clearLibrary();
            page.artists.forEach(artist -> put("artists", artist));
            page.albums.forEach(album -> put("albums", album));
            page.tracks.forEach(track -> put("tracks", track));
            for (var deletion : page.deletedIds) {
                for (var table : List.of("artists", "albums", "tracks"))
                    getWritableDatabase().delete(table, "id = ?", new String[] {deletion});
            }
            setCursor(LIBRARY_CURSOR, page);
        });
        return page.hasMore;
    }

    /** All tracks of the server with their downloaded files, the URL is for their covers */
    public List<ServerTrack> getServerTracks(String serverUrl, List<Download> files) {
        var artists = new HashMap<String, ArtistInfo>();
        query("SELECT id, name, cover_id FROM artists", cursor -> {
            var name = cursor.getString(1);
            return new ArtistInfo(
                cursor.getString(0), ArtistInfo.localId(name), name, getCoverUri(serverUrl, cursor.getString(2)));
        }).forEach(artist -> artists.put(artist.id(), artist));

        var albums = new HashMap<String, AlbumInfo>();
        query("SELECT id, identity, title, artist, artist_ids, year, cover_id FROM albums", cursor -> {
            var id = cursor.getString(0);
            var artist = cursor.getString(3);
            var albumArtists = splitIds(cursor.getString(4))
                                   .map(artists::get)
                                   .filter(item -> item != null)
                                   .collect(Collectors.toList());
            return new AlbumInfo(id, AlbumInfo.localId(cursor.getString(1)), cursor.getString(2), artist,
                albumArtists.isEmpty() ? List.of(ArtistInfo.ofLocal(artist)) : albumArtists, cursor.getInt(5),
                getCoverUri(serverUrl, cursor.getString(6)));
        }).forEach(album -> albums.put(album.id(), album));

        var downloads = files.stream().collect(Collectors.toMap(Download::trackId, download -> download));
        var tracks = new ArrayList<ServerTrack>();
        try (
            var cursor = getReadableDatabase().rawQuery("SELECT id, identity, album_id, title, artist, disc, position, "
                    + "duration, cover_id, available, file_name, catalog FROM tracks",
                null)) {
            while (cursor.moveToNext()) {
                var id = cursor.getString(0);
                var album = albums.get(cursor.getString(2));
                if (album == null)
                    continue;
                var coverUri = getCoverUri(serverUrl, cursor.getString(8));
                if (coverUri == null)
                    coverUri = album.coverUri();
                var track = new Track(id, null, cursor.getString(3), cursor.getString(4), album, cursor.getInt(5),
                    cursor.getInt(6), cursor.getLong(7), coverUri != null ? coverUri : Uri.EMPTY, null,
                    cursor.getInt(11) == 1);
                var download = downloads.get(id);
                var path = download != null ? download.path() : MusicFolder.getPath(cursor.getString(10));
                tracks.add(new ServerTrack(track, cursor.getString(1), cursor.getInt(9) == 1, path, download));
            }
        }
        return tracks;
    }

    private static @Nullable Uri getCoverUri(String serverUrl, @Nullable String coverId) {
        return coverId != null ? Uri.parse(serverUrl + "/api/covers/" + coverId) : null;
    }

    private static Stream<String> splitIds(String ids) {
        return Stream.of(ids.split(",")).filter(id -> !id.isEmpty());
    }

    public @Nullable ServerFile getServerFile(String trackId) {
        return query("SELECT file_name, size FROM tracks WHERE id = ?",
            cursor -> new ServerFile(cursor.getString(0), cursor.getLong(1)), trackId)
            .stream()
            .findFirst()
            .orElse(null);
    }

    // MARK: Downloads
    public List<Download> getDownloads() {
        return query("SELECT track_id, uri, path, size, modified_at FROM downloads",
            cursor
            -> new Download(cursor.getString(0), Uri.parse(cursor.getString(1)), cursor.getString(2), cursor.getLong(3),
                cursor.getLong(4)));
    }

    public void addDownload(Download download) {
        var values = new ContentValues();
        values.put("track_id", download.trackId());
        values.put("uri", download.uri().toString());
        values.put("path", download.path());
        values.put("size", download.size());
        values.put("modified_at", download.modifiedAt());
        put("downloads", values);
    }

    public void deleteDownload(String trackId) {
        getWritableDatabase().delete("downloads", "track_id = ?", new String[] {trackId});
    }

    // MARK: User data
    public UserData getUserData() {
        var likes = query("SELECT item_id, item_type FROM likes WHERE liked = 1 ORDER BY updated_at DESC",
            cursor -> List.of(cursor.getString(0), cursor.getString(1)));
        return new UserData(likes.stream().map(like -> like.get(0)).collect(Collectors.toSet()),
            likes.stream()
                .filter(like -> like.get(1).equals("track"))
                .map(like -> like.get(0))
                .collect(Collectors.toList()),
            query("SELECT " + PLAYLIST_COLUMNS + " FROM playlists WHERE deleted = 0 ORDER BY name COLLATE NOCASE",
                Database::readPlaylist),
            query("SELECT track_id FROM plays GROUP BY track_id ORDER BY MAX(played_at) DESC LIMIT ?",
                cursor -> cursor.getString(0), String.valueOf(MAX_PLAYED_TRACKS)),
            new HashSet<>(query("SELECT queue_id FROM pins", cursor -> cursor.getString(0))));
    }

    public void setLiked(String itemType, String itemId, boolean isLiked) {
        put("likes", toLike(itemType, itemId, isLiked, Instant.now().toString()));
    }

    public void savePlaylist(Playlist playlist) {
        // Replacing the row would lose the tracks that the server last sent
        var values = toPlaylist(playlist);
        if (getWritableDatabase().update("playlists", values, "id = ?", new String[] {playlist.id()}) == 0)
            put("playlists", values);
    }

    public void deletePlaylist(String id) {
        var values = new ContentValues();
        values.put("deleted", true);
        values.put("dirty", true);
        getWritableDatabase().update("playlists", values, "id = ?", new String[] {id});
    }

    public void addPlay(String trackId, Instant playedAt) {
        put("plays", toPlay(UUID.randomUUID().toString(), trackId, playedAt.toString()));
    }

    public void setPinned(String queueId, boolean isPinned) {
        if (isPinned) {
            var values = new ContentValues();
            values.put("queue_id", queueId);
            put("pins", values);
        } else {
            getWritableDatabase().delete("pins", "queue_id = ?", new String[] {queueId});
        }
    }

    private static ContentValues toLike(String itemType, String itemId, boolean isLiked, String updatedAt) {
        var values = new ContentValues();
        values.put("item_type", itemType);
        values.put("item_id", itemId);
        values.put("liked", isLiked);
        values.put("updated_at", updatedAt);
        values.put("dirty", true);
        return values;
    }

    private static Playlist readPlaylist(Cursor cursor) {
        return new Playlist(cursor.getString(0), cursor.getString(1), cursor.getInt(2) == 1,
            splitIds(cursor.getString(3)).collect(Collectors.toList()), cursor.getString(4), cursor.getString(5));
    }

    private static Playlist readPlaylist(ContentValues values) {
        return new Playlist(values.getAsString("id"), values.getAsString("name"), values.getAsBoolean("public"),
            splitIds(values.getAsString("track_ids")).collect(Collectors.toList()), values.getAsString("created_at"),
            values.getAsString("updated_at"));
    }

    private static ContentValues toPlaylist(Playlist playlist) {
        var values = new ContentValues();
        values.put("id", playlist.id());
        values.put("name", playlist.name());
        values.put("public", playlist.isPublic());
        values.put("track_ids", String.join(",", playlist.trackIds()));
        values.put("created_at", playlist.createdAt());
        values.put("updated_at", playlist.updatedAt());
        values.put("deleted", false);
        values.put("dirty", true);
        return values;
    }

    private static ContentValues toPlay(String id, String trackId, String playedAt) {
        var values = new ContentValues();
        values.put("id", id);
        values.put("track_id", trackId);
        values.put("played_at", playedAt);
        values.put("dirty", true);
        return values;
    }

    // MARK: User data sync
    public UserChanges getUserChanges() throws JSONException {
        var likes = query("SELECT item_type, item_id, liked, updated_at FROM likes WHERE dirty = 1",
            cursor -> toLike(cursor.getString(0), cursor.getString(1), cursor.getInt(2) == 1, cursor.getString(3)));
        var jsonLikes = new JSONArray();
        for (var like : likes) {
            jsonLikes.put(new JSONObject()
                    .put("itemType", like.getAsString("item_type"))
                    .put("itemId", like.getAsString("item_id"))
                    .put("liked", like.getAsBoolean("liked"))
                    .put("updatedAt", like.getAsString("updated_at")));
        }

        var playlists =
            query("SELECT " + PLAYLIST_COLUMNS + ", deleted, base_track_ids FROM playlists WHERE dirty = 1", cursor -> {
                var values = toPlaylist(readPlaylist(cursor));
                values.put("deleted", cursor.getInt(6) == 1);
                values.put("base_track_ids", cursor.getString(7));
                return values;
            });
        var jsonPlaylists = new JSONArray();
        var jsonDeletedIds = new JSONArray();
        for (var playlist : playlists) {
            if (playlist.getAsBoolean("deleted")) {
                jsonDeletedIds.put(playlist.getAsString("id"));
                continue;
            }
            jsonPlaylists.put(new JSONObject()
                    .put("id", playlist.getAsString("id"))
                    .put("name", playlist.getAsString("name"))
                    .put("public", playlist.getAsBoolean("public"))
                    .put("trackIds", toJsonIds(playlist.getAsString("track_ids")))
                    .put("baseTrackIds", toJsonIds(playlist.getAsString("base_track_ids")))
                    .put("createdAt", playlist.getAsString("created_at"))
                    .put("updatedAt", playlist.getAsString("updated_at")));
        }

        var plays = query("SELECT id, track_id, played_at FROM plays WHERE dirty = 1 ORDER BY played_at LIMIT ?",
            cursor
            -> toPlay(cursor.getString(0), cursor.getString(1), cursor.getString(2)),
            String.valueOf(MAX_SENT_PLAYS));
        var jsonPlays = new JSONArray();
        for (var play : plays) {
            jsonPlays.put(new JSONObject()
                    .put("id", play.getAsString("id"))
                    .put("trackId", play.getAsString("track_id"))
                    .put("playedAt", play.getAsString("played_at")));
        }

        var body = new JSONObject()
                       .put("cursor", getCursor(USER_CURSOR))
                       .putOpt("databaseId", getDatabaseId(USER_CURSOR))
                       .put("limit", PAGE_SIZE)
                       .put("likes", jsonLikes)
                       .put("playlists", jsonPlaylists)
                       .put("plays", jsonPlays)
                       .put("deletedPlaylistIds", jsonDeletedIds);
        return new UserChanges(
            body, likes, playlists, plays.stream().map(play -> play.getAsString("id")).collect(Collectors.toList()));
    }

    private static JSONArray toJsonIds(String ids) {
        return new JSONArray(splitIds(ids).collect(Collectors.toList()));
    }

    /**
     * Saves the answer of the server, returns whether it has more. What changed after it was sent stays dirty until the
     * next sync.
     */
    public boolean applyUserChanges(UserChanges sent, byte[] data) throws IOException {
        var changes = new SyncReader.UserPage(data);
        inTransaction(() -> {
            var db = getWritableDatabase();
            for (var like : sent.likes()) {
                db.execSQL("UPDATE likes SET dirty = 0 WHERE item_id = ? AND updated_at = ?",
                    new String[] {like.getAsString("item_id"), like.getAsString("updated_at")});
            }
            for (var playlist : sent.playlists()) {
                var isDeleted = playlist.getAsBoolean("deleted");
                db.execSQL(isDeleted ? "DELETE FROM playlists WHERE id = ? AND deleted = 1"
                                     : "UPDATE playlists SET dirty = 0 WHERE id = ? AND updated_at = ? AND deleted = 0",
                    isDeleted ? new String[] {playlist.getAsString("id")}
                              : new String[] {playlist.getAsString("id"), playlist.getAsString("updated_at")});
                // The server only answers with the playlists that are not the same as what was sent
                db.execSQL("UPDATE playlists SET base_track_ids = ? WHERE id = ?",
                    new String[] {playlist.getAsString("track_ids"), playlist.getAsString("id")});
            }
            for (var id : sent.playIds())
                db.execSQL("UPDATE plays SET dirty = 0 WHERE id = ?", new String[] {id});
            // Just like the library
            if (isRestarted(USER_CURSOR, changes)) {
                for (var table : List.of("likes", "playlists", "plays"))
                    db.delete(table, "dirty = 0", null);
                db.execSQL("UPDATE playlists SET base_track_ids = ''");
            }

            var dirtyIds =
                new HashSet<>(query("SELECT item_id FROM likes WHERE dirty = 1", cursor -> cursor.getString(0)));
            for (var like : changes.likes) {
                if (!dirtyIds.contains(like.getAsString("item_id")))
                    put("likes", like);
            }
            for (var playlist : changes.playlists)
                mergePlaylist(playlist);
            for (var id : changes.deletedPlaylistIds)
                db.delete("playlists", "id = ?", new String[] {id});
            for (var play : changes.plays)
                db.insertWithOnConflict("plays", null, play, SQLiteDatabase.CONFLICT_IGNORE);
            setCursor(USER_CURSOR, changes);
        });
        return changes.hasMore;
    }

    // A playlist that also changed on this device is merged and stays dirty, a deleted one stays deleted
    private void mergePlaylist(ContentValues server) {
        var id = server.getAsString("id");
        var merged = query("SELECT " + PLAYLIST_COLUMNS + ", base_track_ids FROM playlists WHERE id = ? AND dirty = 1",
            cursor
            -> readPlaylist(cursor).merge(
                splitIds(cursor.getString(6)).collect(Collectors.toList()), readPlaylist(server)),
            id);
        var isDeleted = !query("SELECT 1 FROM playlists WHERE id = ? AND deleted = 1", cursor -> true, id).isEmpty();
        var values = merged.isEmpty() ? server : toPlaylist(merged.get(0));
        values.put("deleted", isDeleted);
        values.put("base_track_ids", server.getAsString("track_ids"));
        put("playlists", values);
    }

    public boolean hasUserChanges() {
        return query("SELECT EXISTS (SELECT 1 FROM likes WHERE dirty = 1) OR EXISTS (SELECT 1 FROM playlists WHERE"
                + " dirty = 1) OR EXISTS (SELECT 1 FROM plays WHERE dirty = 1)",
            cursor -> cursor.getInt(0) == 1)
            .get(0);
    }
}

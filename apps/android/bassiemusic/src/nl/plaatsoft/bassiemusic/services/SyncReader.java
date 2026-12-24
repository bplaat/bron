/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import android.content.ContentValues;
import android.util.JsonReader;
import android.util.JsonToken;

import org.jspecify.annotations.Nullable;

/**
 * Reads the answers of the sync routes of the server into rows of the database. They are read as a stream, because a
 * library is too large to hold as JSON objects.
 */
abstract class SyncReader {
    private final JsonReader reader;
    long cursor;
    // The database of the server, another one is a restored backup
    @Nullable String databaseId;
    boolean hasMore;

    private SyncReader(byte[] data) {
        reader = new JsonReader(new InputStreamReader(new ByteArrayInputStream(data), StandardCharsets.UTF_8));
    }

    interface FieldReader {
        void read(String name) throws IOException;
    }

    // Fields that are null are left out
    void readObject(FieldReader fieldReader) throws IOException {
        reader.beginObject();
        while (reader.hasNext()) {
            var name = reader.nextName();
            if (reader.peek() == JsonToken.NULL)
                reader.nextNull();
            else
                fieldReader.read(name);
        }
        reader.endObject();
    }

    // Every object is a row with the fields that have a column
    List<ContentValues> readRows(Map<String, String> columns) throws IOException {
        var rows = new ArrayList<ContentValues>();
        reader.beginArray();
        while (reader.hasNext()) {
            var values = new ContentValues();
            readObject(name -> {
                var column = columns.get(name);
                if (column == null)
                    reader.skipValue();
                else if (reader.peek() == JsonToken.BOOLEAN)
                    values.put(column, reader.nextBoolean());
                else if (reader.peek() == JsonToken.BEGIN_ARRAY)
                    values.put(column, String.join(",", readStrings()));
                else
                    values.put(column, reader.nextString());
            });
            rows.add(values);
        }
        reader.endArray();
        return rows;
    }

    List<String> readStrings() throws IOException {
        var strings = new ArrayList<String>();
        reader.beginArray();
        while (reader.hasNext())
            strings.add(reader.nextString());
        reader.endArray();
        return strings;
    }

    String readString() throws IOException {
        return reader.nextString();
    }

    long readLong() throws IOException {
        return reader.nextLong();
    }

    boolean readBoolean() throws IOException {
        return reader.nextBoolean();
    }

    void skip() throws IOException {
        reader.skipValue();
    }

    // MARK: Library
    static class LibraryPage extends SyncReader {
        private static final Map<String, String> ARTIST_COLUMNS =
            Map.of("id", "id", "name", "name", "coverId", "cover_id");
        private static final Map<String, String> ALBUM_COLUMNS = Map.of("id", "id", "identity", "identity", "title",
            "title", "artist", "artist", "artistIds", "artist_ids", "year", "year", "coverId", "cover_id");
        private static final Map<String, String> TRACK_COLUMNS = Map.ofEntries(Map.entry("id", "id"),
            Map.entry("identity", "identity"), Map.entry("albumId", "album_id"), Map.entry("title", "title"),
            Map.entry("artist", "artist"), Map.entry("disc", "disc"), Map.entry("track", "position"),
            Map.entry("durationMs", "duration"), Map.entry("coverId", "cover_id"), Map.entry("fileName", "file_name"),
            Map.entry("size", "size"), Map.entry("available", "available"), Map.entry("catalog", "catalog"));

        List<ContentValues> artists = List.of();
        List<ContentValues> albums = List.of();
        List<ContentValues> tracks = List.of();
        List<String> deletedIds = new ArrayList<>();

        LibraryPage(byte[] data) throws IOException {
            super(data);
            readObject(name -> {
                switch (name) {
                    case "cursor" -> cursor = readLong();
                    case "databaseId" -> databaseId = readString();
                    case "hasMore" -> hasMore = readBoolean();
                    case "artists" -> artists = readRows(ARTIST_COLUMNS);
                    case "albums" -> albums = readRows(ALBUM_COLUMNS);
                    case "tracks" -> tracks = readRows(TRACK_COLUMNS);
                    case "deletions" -> {
                        for (var deletion : readRows(Map.of("id", "id")))
                            deletedIds.add(deletion.getAsString("id"));
                    }
                    default -> skip();
                }
            });
        }
    }

    // MARK: User data
    static class UserPage extends SyncReader {
        private static final Map<String, String> LIKE_COLUMNS =
            Map.of("itemType", "item_type", "itemId", "item_id", "liked", "liked", "updatedAt", "updated_at");
        private static final Map<String, String> PLAYLIST_COLUMNS = Map.of("id", "id", "name", "name", "public",
            "public", "trackIds", "track_ids", "createdAt", "created_at", "updatedAt", "updated_at");
        private static final Map<String, String> PLAY_COLUMNS =
            Map.of("id", "id", "trackId", "track_id", "playedAt", "played_at");

        List<ContentValues> likes = List.of();
        List<ContentValues> playlists = List.of();
        List<ContentValues> plays = List.of();
        List<String> deletedPlaylistIds = List.of();

        UserPage(byte[] data) throws IOException {
            super(data);
            readObject(name -> {
                switch (name) {
                    case "cursor" -> cursor = readLong();
                    case "databaseId" -> databaseId = readString();
                    case "hasMore" -> hasMore = readBoolean();
                    case "likes" -> likes = readRows(LIKE_COLUMNS);
                    case "playlists" -> playlists = readRows(PLAYLIST_COLUMNS);
                    case "plays" -> plays = readRows(PLAY_COLUMNS);
                    case "deletedPlaylistIds" -> deletedPlaylistIds = readStrings();
                    default -> skip();
                }
            });
        }
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import android.Manifest;
import android.content.ContentUris;
import android.content.Context;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;

import com.google.common.base.CharMatcher;
import com.google.common.base.Splitter;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.AlbumInfo;
import nl.plaatsoft.bassiemusic.models.ArtistInfo;
import nl.plaatsoft.bassiemusic.models.FileName;
import nl.plaatsoft.bassiemusic.models.Identity;
import nl.plaatsoft.bassiemusic.models.LocalTrack;
import nl.plaatsoft.bassiemusic.models.Track;

import org.jspecify.annotations.Nullable;

/** Reads the tracks on the device from the Android media store */
public class MediaStoreReader {
    public static final String PERMISSION = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        ? Manifest.permission.READ_MEDIA_AUDIO
        : Manifest.permission.READ_EXTERNAL_STORAGE;

    // Commas and slashes are part of names like "Tyler, The Creator" and "AC/DC". The files of music-dl have a tag for
    // every artist, of which the media store only gives the first.
    private static final Splitter ARTISTS_SPLITTER =
        Splitter.on(CharMatcher.anyOf(";\0")).trimResults().omitEmptyStrings();

    private final Context context;
    private final Cursor cursor;
    private final Map<Long, String> albumArtists = new HashMap<>();

    private MediaStoreReader(Context context, Cursor cursor) {
        this.context = context;
        this.cursor = cursor;
    }

    public static List<LocalTrack> readTracks(Context context) {
        if (context.checkSelfPermission(PERMISSION) != PackageManager.PERMISSION_GRANTED)
            return List.of();

        var columns = new ArrayList<>(
            List.of(MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE, MediaStore.Audio.Media.ARTIST,
                MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.ALBUM_ID, MediaStore.Audio.Media.TRACK,
                MediaStore.Audio.Media.YEAR, MediaStore.Audio.Media.DURATION, MediaStore.Audio.Media.DISPLAY_NAME));
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R)
            columns.addAll(List.of(MediaStore.Audio.Media.ALBUM_ARTIST, MediaStore.Audio.Media.COMPILATION));
        columns.add(Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ? MediaStore.Audio.Media.RELATIVE_PATH
                                                                   : MediaStore.Audio.Media.DATA);

        try (var cursor = context.getContentResolver().query(
                 MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, columns.toArray(new String[0]), null, null, null)) {
            var tracks = new ArrayList<LocalTrack>();
            if (cursor != null) {
                var reader = new MediaStoreReader(context, cursor);
                reader.findAlbumArtists();
                cursor.moveToPosition(-1);
                while (cursor.moveToNext())
                    tracks.add(reader.readTrack());
            }
            return tracks;
        }
    }

    // Albums without an album artist tag are from the first artist of most tracks, or from various artists
    private void findAlbumArtists() {
        var artistCounts = new HashMap<Long, Map<String, Integer>>();
        while (cursor.moveToNext()) {
            var artists = getArtists(MediaStore.Audio.Media.ARTIST);
            if (!artists.isEmpty()) {
                artistCounts.computeIfAbsent(getLong(MediaStore.Audio.Media.ALBUM_ID), id -> new HashMap<>())
                    .merge(artists.get(0), 1, Integer::sum);
            }
        }
        for (var album : artistCounts.entrySet()) {
            var trackCount = album.getValue().values().stream().mapToInt(count -> count).sum();
            albumArtists.put(album.getKey(),
                album.getValue()
                    .entrySet()
                    .stream()
                    .filter(artist -> artist.getValue() * 2 > trackCount)
                    .map(Map.Entry::getKey)
                    .findFirst()
                    .orElse(Identity.VARIOUS_ARTISTS));
        }
    }

    private LocalTrack readTrack() {
        var id = Track.mediaStoreId(getLong(MediaStore.Audio.Media._ID));
        var albumId = getLong(MediaStore.Audio.Media.ALBUM_ID);
        var title = getString(MediaStore.Audio.Media.TITLE);
        var albumTitle = getString(MediaStore.Audio.Media.ALBUM);
        // The media store adds the disc number as thousands to the track number
        var trackNumber = (int)getLong(MediaStore.Audio.Media.TRACK);
        var position = trackNumber % 1000;
        var disc = Math.max(trackNumber / 1000, 1);
        var artists = getArtists(MediaStore.Audio.Media.ARTIST);

        var albumArtist = getAlbumArtist(albumId);

        // Without a title tag the media store gives the file name as title, and the folder as album
        var name = getString(MediaStore.Audio.Media.DISPLAY_NAME).replaceFirst("\\.[^.]*$", "");
        if (title.isEmpty())
            title = name;
        if (artists.isEmpty() && title.equals(name)) {
            var tags = FileName.parse(name);
            title = tags.title();
            if (tags.artist() != null) {
                artists = List.of(tags.artist());
                if (!hasAlbumArtistTag())
                    albumArtist = tags.artist();
            }
            var folders = Splitter.on('/').splitToList(getRelativePath());
            if (tags.album() != null && folders.size() > 1 && albumTitle.equals(folders.get(folders.size() - 2)))
                albumTitle = tags.album();
            if (trackNumber == 0) {
                position = tags.track();
                disc = Math.max(tags.disc(), 1);
            }
        }

        // The server uses the first artist for an album without album artist, but it knows all tags
        var identityArtist = albumArtist;
        if (identityArtist == null || (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !hasAlbumArtistTag()))
            identityArtist = artists.isEmpty() ? Identity.UNKNOWN_ARTIST : artists.get(0);
        var identity = Identity.of(identityArtist, albumTitle, String.valueOf(disc), String.valueOf(position), title);

        var artistName =
            artists.isEmpty() ? context.getString(R.string.library_unknown_artist) : String.join(", ", artists);
        ArtistInfo albumArtistInfo;
        if (Identity.VARIOUS_ARTISTS.equals(albumArtist))
            albumArtistInfo =
                ArtistInfo.ofLocal(context.getString(R.string.library_various_artists), Identity.VARIOUS_ARTISTS);
        else if (albumArtist != null)
            albumArtistInfo = ArtistInfo.ofLocal(albumArtist);
        else if (!artists.isEmpty())
            albumArtistInfo = ArtistInfo.ofLocal(artists.get(0));
        else
            albumArtistInfo = ArtistInfo.ofLocal(artistName, Identity.UNKNOWN_ARTIST);

        var track = new Track(id, id, title, artistName,
            AlbumInfo.ofLocal(albumTitle, albumArtistInfo, (int)getLong(MediaStore.Audio.Media.YEAR)), disc, position,
            getLong(MediaStore.Audio.Media.DURATION),
            ContentUris.withAppendedId(Uri.parse("content://media/external/audio/albumart"), albumId),
            ContentUris.withAppendedId(
                MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, getLong(MediaStore.Audio.Media._ID)),
            false);
        return new LocalTrack(track, identity, getRelativePath());
    }

    // The album artist or compilation tag is only known since Android 11
    private boolean hasAlbumArtistTag() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
            && (!getString(MediaStore.Audio.Media.ALBUM_ARTIST).isEmpty()
                || getLong(MediaStore.Audio.Media.COMPILATION) == 1);
    }

    private @Nullable String getAlbumArtist(long albumId) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            var artists = getArtists(MediaStore.Audio.Media.ALBUM_ARTIST);
            if (!artists.isEmpty())
                return artists.get(0);
            if (getLong(MediaStore.Audio.Media.COMPILATION) == 1)
                return Identity.VARIOUS_ARTISTS;
        }
        return albumArtists.get(albumId);
    }

    private String getRelativePath() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
            return getString(MediaStore.Audio.Media.RELATIVE_PATH) + getString(MediaStore.Audio.Media.DISPLAY_NAME);
        // Other volumes are mounted like /storage/1234-5678
        var path = getString(MediaStore.Audio.Media.DATA);
        var primaryPath = Environment.getExternalStorageDirectory().getPath();
        return path.replaceFirst(path.startsWith(primaryPath) ? primaryPath + "/" : "^/storage/[^/]+/", "");
    }

    private List<String> getArtists(String column) {
        return ARTISTS_SPLITTER.splitToList(getString(column));
    }

    private long getLong(String column) {
        return cursor.getLong(cursor.getColumnIndexOrThrow(column));
    }

    // Tags that are missing are null or unknown
    private String getString(String column) {
        var value = cursor.getString(cursor.getColumnIndexOrThrow(column));
        return value == null || value.equals(MediaStore.UNKNOWN_STRING) ? "" : value.trim();
    }
}

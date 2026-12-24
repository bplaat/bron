/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;

import android.net.Uri;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;

import org.jspecify.annotations.Nullable;

/**
 * A track of the library. A track on the server has the ID of the server, and also has a file and local ID when it is
 * on the device. The position is 0 when it is unknown. A catalog track is only known from Deezer or Spotify, so the
 * server has no file of it.
 */
public record Track(String id, @Nullable String localId, String title, String artist, AlbumInfo album, int disc,
    int position, long duration, Uri coverUri, @Nullable Uri fileUri, boolean isCatalog) {
    static final String LOCAL_PREFIX = "local:";
    private static final String URI_SCHEME = "bassiemusic";

    /** The ID of a track in the Android media store */
    public static String mediaStoreId(long id) {
        return LOCAL_PREFIX + id;
    }

    /** A cover that is replaced by another one when it can't be loaded, which is in the fragment of the URI */
    public static Uri withFallback(Uri coverUri, Uri fallbackUri) {
        return coverUri.buildUpon().fragment(fallbackUri.buildUpon().fragment(null).build().toString()).build();
    }

    /** The ID of the track in the URI of a media item */
    public static @Nullable String getId(Uri uri) {
        return URI_SCHEME.equals(uri.getScheme()) ? uri.getSchemeSpecificPart() : null;
    }

    /** Whether it is the ID of a track, album or artist on the server */
    public static boolean isServerId(String id) {
        return !id.startsWith(LOCAL_PREFIX);
    }

    public boolean isOnServer() {
        return isServerId(id);
    }

    public boolean hasFile() {
        return fileUri != null;
    }

    /** This track of the server with a file on the device, the picture in the file also works offline */
    public Track withFile(@Nullable String localId, Uri fileUri, @Nullable Uri fileCoverUri) {
        return new Track(id, localId, title, artist, album, disc, position, duration,
            fileCoverUri != null ? withFallback(fileCoverUri, coverUri) : coverUri, fileUri, false);
    }

    // The player finds the file or stream of the track at the moment that it opens it
    public MediaItem toMediaItem() {
        return new MediaItem.Builder()
            .setMediaId(id)
            .setUri(Uri.fromParts(URI_SCHEME, id, null))
            .setMediaMetadata(new MediaMetadata.Builder()
                    .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                    .setIsPlayable(true)
                    .setIsBrowsable(false)
                    .setTitle(title)
                    .setArtist(artist)
                    .setAlbumTitle(album.title())
                    .setAlbumArtist(album.artist())
                    .setArtworkUri(coverUri)
                    .setDurationMs(duration)
                    .build())
            .build();
    }

    public static long totalDuration(List<Track> tracks) {
        return tracks.stream().mapToLong(Track::duration).sum();
    }

    public static String formatDuration(long ms) {
        var s = ms / 1000;
        if (s >= 3600) {
            return String.format("%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60);
        } else {
            return String.format("%d:%02d", s / 60, s % 60);
        }
    }
}

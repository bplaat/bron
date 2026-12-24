/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;

import android.net.Uri;

import org.jspecify.annotations.Nullable;

/**
 * The tags of an album, with at least one album artist and year 0 when it is unknown. The local ID is made of its first
 * artist and title, an album on the server has another ID.
 */
public record AlbumInfo(String id, String localId, String title, String artist, List<ArtistInfo> artists, int year,
    @Nullable Uri coverUri) {
    /** The local ID of an album with this identity */
    public static String localId(String identity) {
        return Track.LOCAL_PREFIX + identity;
    }

    public static AlbumInfo ofLocal(String title, ArtistInfo artist, int year) {
        var localId = artist.localId() + "|" + Identity.of(title);
        return new AlbumInfo(localId, localId, title, artist.name(), List.of(artist), year, null);
    }
}

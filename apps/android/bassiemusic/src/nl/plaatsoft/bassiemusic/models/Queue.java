/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;
import java.util.stream.Collectors;

import androidx.media3.common.MediaItem;

/** The tracks that are played after each other, the ID finds them back in the library after a restart */
public record Queue(String id, List<Track> tracks) {
    public static final String TRACKS_ID = "tracks";
    public static final String LIKED_ID = "liked";
    public static final String PLAYED_ID = "played";
    public static final String ALBUM_PREFIX = "album:";
    public static final String ARTIST_PREFIX = "artist:";
    public static final String PLAYLIST_PREFIX = "playlist:";

    public int indexOf(String trackId) {
        for (var i = 0; i < tracks.size(); i++) {
            if (tracks.get(i).id().equals(trackId))
                return i;
        }
        return -1;
    }

    public int randomIndex() {
        return (int)(Math.random() * tracks.size());
    }

    public List<MediaItem> toMediaItems() {
        return tracks.stream().map(Track::toMediaItem).collect(Collectors.toList());
    }
}

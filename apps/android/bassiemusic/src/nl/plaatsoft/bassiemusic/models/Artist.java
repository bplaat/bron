/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;
import java.util.stream.Collectors;

import android.net.Uri;

/** An album artist with at least one album, the newest album is first */
public record Artist(ArtistInfo info, List<Album> albums) {
    public String id() {
        return info.id();
    }

    public String name() {
        return info.name();
    }

    public Uri coverUri() {
        var albumCoverUri = albums.get(0).coverUri();
        var coverUri = info.coverUri();
        return coverUri != null ? Track.withFallback(coverUri, albumCoverUri) : albumCoverUri;
    }

    public List<Track> tracks() {
        return albums.stream().flatMap(album -> album.tracks().stream()).collect(Collectors.toList());
    }

    public Queue toQueue() {
        return new Queue(Queue.ARTIST_PREFIX + id(), tracks());
    }
}

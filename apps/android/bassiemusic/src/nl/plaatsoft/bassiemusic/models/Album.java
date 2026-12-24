/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;

import android.net.Uri;

/** An album with at least one track, the tracks are in disc and track order */
public record Album(List<Track> tracks) {
    public AlbumInfo info() {
        return tracks.get(0).album();
    }

    public String id() {
        return info().id();
    }

    public String title() {
        return info().title();
    }

    public String artist() {
        return info().artist();
    }

    public int year() {
        return info().year();
    }

    /** The cover of the server, or of a track on the device when there is one so it also works offline */
    public Uri coverUri() {
        var coverUri = info().coverUri();
        var file = tracks.stream().filter(Track::hasFile).findFirst();
        if (coverUri == null)
            return file.orElse(tracks.get(0)).coverUri();
        return file.map(track -> Track.withFallback(track.coverUri(), coverUri)).orElse(coverUri);
    }

    public Queue toQueue() {
        return new Queue(Queue.ALBUM_PREFIX + id(), tracks);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.time.Instant;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.UUID;

/** A playlist of the user, the times are in the ISO 8601 format of the server */
public record
    Playlist(String id, String name, boolean isPublic, List<String> trackIds, String createdAt, String updatedAt) {
    public static final int MAX_NAME_LENGTH = 128;
    public static final int MAX_TRACKS = 10_000;

    public static Playlist create(String name, List<String> trackIds) {
        var now = Instant.now().toString();
        return new Playlist(UUID.randomUUID().toString(), name, false, trackIds, now, now);
    }

    public Playlist withName(String name) {
        return new Playlist(id, name, isPublic, trackIds, createdAt, Instant.now().toString());
    }

    public Playlist withTrackIds(List<String> trackIds) {
        return new Playlist(id, name, isPublic, trackIds, createdAt, Instant.now().toString());
    }

    public String queueId() {
        return Queue.PLAYLIST_PREFIX + id;
    }

    // MARK: Merging
    /**
     * Merges the changes of the server into this playlist. The newest name, visibility and order win, and of the tracks
     * the changes of both since the base are kept.
     */
    public Playlist merge(List<String> baseTrackIds, Playlist server) {
        var isServerNewest = Instant.parse(server.updatedAt).isAfter(Instant.parse(updatedAt));
        var newest = isServerNewest ? server : this;
        var mergedIds = mergeTrackIds(baseTrackIds, newest.trackIds, isServerNewest ? trackIds : server.trackIds);
        return new Playlist(id, newest.name, newest.isPublic,
            mergedIds.subList(0, Math.min(mergedIds.size(), MAX_TRACKS)), server.createdAt, newest.updatedAt);
    }

    // A track can be in a playlist more than once, so also count which one it is
    private record Place(String trackId, int count) {
        static List<Place> of(List<String> trackIds) {
            var counts = new HashMap<String, Integer>();
            var places = new ArrayList<Place>(trackIds.size());
            for (var trackId : trackIds)
                places.add(new Place(trackId, counts.merge(trackId, 1, Integer::sum)));
            return places;
        }
    }

    /**
     * What one of the versions removed since the base is gone and what one of them added is there, in the order of the
     * newest version. The same as in the shared library of the server.
     */
    static List<String> mergeTrackIds(List<String> base, List<String> newest, List<String> other) {
        var basePlaces = new HashSet<>(Place.of(base));
        var newestPlaces = Place.of(newest);
        var otherPlaces = Place.of(other);
        var inNewest = new HashSet<>(newestPlaces);
        var inOther = new HashSet<>(otherPlaces);

        // The tracks that were added after each track of the newest version, or at the start
        var merged = new ArrayList<String>();
        var added = new HashMap<Place, List<String>>();
        var target = merged;
        for (var place : otherPlaces) {
            if (inNewest.contains(place)) {
                target = new ArrayList<>();
                added.put(place, target);
            } else if (!basePlaces.contains(place)) {
                target.add(place.trackId);
            }
        }
        for (var place : newestPlaces) {
            if (inOther.contains(place) || !basePlaces.contains(place))
                merged.add(place.trackId);
            merged.addAll(added.getOrDefault(place, List.of()));
        }
        return merged;
    }
}

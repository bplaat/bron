/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * What the user did with the music of the server: the likes with the newest first, the playlists, the last played
 * tracks and the queues that are kept offline
 */
public record UserData(Set<String> likedIds, List<String> likedTrackIds, List<Playlist> playlists,
    List<String> playedTrackIds, Set<String> pinnedQueueIds) {
    public static final UserData EMPTY = new UserData(Set.of(), List.of(), List.of(), List.of(), Set.of());

    public UserData withLikedIds(Set<String> likedIds) {
        return new UserData(likedIds, likedTrackIds, playlists, playedTrackIds, pinnedQueueIds);
    }

    public UserData withPlaylists(List<Playlist> playlists) {
        return new UserData(likedIds, likedTrackIds, playlists, playedTrackIds, pinnedQueueIds);
    }

    public UserData withPinnedQueueIds(Set<String> pinnedQueueIds) {
        return new UserData(likedIds, likedTrackIds, playlists, playedTrackIds, pinnedQueueIds);
    }

    /** The same set with or without an ID */
    public static Set<String> with(Set<String> ids, String id, boolean isAdded) {
        var newIds = new HashSet<>(ids);
        if (isAdded)
            newIds.add(id);
        else
            newIds.remove(id);
        return newIds;
    }
}

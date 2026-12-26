/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;
import java.util.stream.Collectors;
import java.util.stream.Stream;

import android.net.Uri;

import org.jspecify.annotations.Nullable;

/**
 * All music with the likes and playlists of the user. The music on the device and on the server is merged, so the same
 * track is there once.
 */
public final class Library {
    private static final Comparator<Track> ALBUM_ORDER =
        Comparator.comparingInt(Track::disc)
            .thenComparingInt(Track::position)
            .thenComparing(Track::title, String.CASE_INSENSITIVE_ORDER);

    private final List<Artist> artists;
    private final List<Album> albums;
    private final List<Track> tracks;
    // By their ID, and by their local ID that they had before they were found on the server
    private final Map<String, Artist> artistsById;
    private final Map<String, Album> albumsById;
    private final Map<String, Track> tracksById;
    private final UserData userData;
    private final boolean hasAccount;
    private final boolean isOnline;

    private Library(List<Artist> artists, List<Album> albums, List<Track> tracks, Map<String, Artist> artistsById,
        Map<String, Album> albumsById, Map<String, Track> tracksById, UserData userData, boolean hasAccount,
        boolean isOnline) {
        this.artists = artists;
        this.albums = albums;
        this.tracks = tracks;
        this.artistsById = artistsById;
        this.albumsById = albumsById;
        this.tracksById = tracksById;
        this.userData = userData;
        this.hasAccount = hasAccount;
        this.isOnline = isOnline;
    }

    // MARK: Merging
    /**
     * The artists are sorted by name, the albums by title and the tracks by the artist of their album. The artists on
     * the device get their photo, null when they have none.
     */
    public static Library of(
        List<LocalTrack> localTracks, List<ServerTrack> serverTracks, Function<String, @Nullable Uri> artistPhotos) {
        var tracksById = new HashMap<String, Track>();
        var tracks = merge(localTracks, serverTracks, tracksById);

        var albumTracks = new LinkedHashMap<String, List<Track>>();
        for (var track : tracks) {
            tracksById.put(track.id(), track);
            albumTracks.computeIfAbsent(track.album().id(), id -> new ArrayList<>()).add(track);
        }
        var albums = new ArrayList<Album>();
        var albumsById = new HashMap<String, Album>();
        for (var item : albumTracks.values()) {
            item.sort(ALBUM_ORDER);
            var album = new Album(item);
            albums.add(album);
            albumsById.put(album.id(), album);
            albumsById.put(album.info().localId(), album);
        }
        albums.sort(Comparator.comparing(Album::artist, String.CASE_INSENSITIVE_ORDER)
                .thenComparing(Album::title, String.CASE_INSENSITIVE_ORDER));
        var sortedTracks = albums.stream().flatMap(album -> album.tracks().stream()).collect(Collectors.toList());

        var artistAlbums = new LinkedHashMap<String, Artist>();
        albums.stream().sorted(Comparator.comparingInt(Album::year).reversed()).forEach(album -> {
            for (var artist : album.info().artists())
                artistAlbums
                    .computeIfAbsent(artist.id(), id -> new Artist(withPhoto(artist, artistPhotos), new ArrayList<>()))
                    .albums()
                    .add(album);
        });
        var artists = artistAlbums.values()
                          .stream()
                          .sorted(Comparator.comparing(Artist::name, String.CASE_INSENSITIVE_ORDER))
                          .collect(Collectors.toList());
        var artistsById = new HashMap<String, Artist>();
        for (var artist : artists) {
            artistsById.put(artist.id(), artist);
            artistsById.put(artist.info().localId(), artist);
        }
        albums.sort(Comparator.comparing(Album::title, String.CASE_INSENSITIVE_ORDER));
        return new Library(
            artists, albums, sortedTracks, artistsById, albumsById, tracksById, UserData.EMPTY, false, false);
    }

    private static ArtistInfo withPhoto(ArtistInfo artist, Function<String, @Nullable Uri> artistPhotos) {
        if (artist.coverUri() != null || Track.isServerId(artist.id()))
            return artist;
        var photo = artistPhotos.apply(artist.id());
        return photo != null ? new ArtistInfo(artist.id(), artist.localId(), artist.name(), photo) : artist;
    }

    private static List<Track> merge(
        List<LocalTrack> localTracks, List<ServerTrack> serverTracks, Map<String, Track> tracksById) {
        var localByIdentity = new HashMap<String, List<LocalTrack>>();
        var localByPath = new HashMap<String, LocalTrack>();
        // Without a server there is nothing to find
        if (!serverTracks.isEmpty()) {
            for (var local : localTracks) {
                localByIdentity.computeIfAbsent(local.identity(), identity -> new ArrayList<>(1)).add(local);
                localByPath.put(local.relativePath(), local);
            }
        }

        var tracks = new ArrayList<Track>(localTracks.size() + serverTracks.size());
        var albums = new HashMap<String, AlbumInfo>();
        var artists = new HashMap<String, ArtistInfo>();
        var mergedIds = new HashSet<String>();
        for (var server : serverTracks) {
            var track = server.track();
            // The tags of a downloaded file can be different on the device, so it is found by its path. That also finds
            // the files of an earlier install, which has no list of downloads anymore.
            var download = server.download();
            var files = localByIdentity.getOrDefault(server.identity(), List.of())
                            .stream()
                            .filter(local -> Identity.isSameDuration(local.track().duration(), track.duration()))
                            .collect(Collectors.toCollection(ArrayList::new));
            var downloaded = localByPath.get(server.path());
            if (downloaded != null
                && (download != null || Identity.isSameDuration(downloaded.track().duration(), track.duration())))
                files.add(0, downloaded);

            if (!files.isEmpty()) {
                var local = files.get(0).track();
                var merged = track.withFile(local.id(), Objects.requireNonNull(local.fileUri()), local.coverUri());
                tracks.add(merged);
                for (var file : files) {
                    mergedIds.add(file.track().id());
                    tracksById.put(file.track().id(), merged);
                }
            } else if (download != null) {
                tracks.add(track.withFile(null, download.uri(), null));
            } else if (server.isAvailable()) {
                tracks.add(track);
            } else {
                continue;
            }
            albums.putIfAbsent(track.album().localId(), track.album());
            for (var artist : track.album().artists())
                artists.putIfAbsent(artist.localId(), artist);
        }

        // The other tracks on the device are added to the albums and artists of the server
        for (var local : localTracks) {
            var track = local.track();
            if (mergedIds.contains(track.id()))
                continue;
            var album = albums.computeIfAbsent(track.album().localId(), id -> {
                var info = track.album();
                return new AlbumInfo(info.id(), id, info.title(), info.artist(),
                    info.artists()
                        .stream()
                        .map(artist -> artists.computeIfAbsent(artist.localId(), artistId -> artist))
                        .collect(Collectors.toList()),
                    info.year(), null);
            });
            tracks.add(new Track(track.id(), track.localId(), track.title(), track.artist(), album, track.disc(),
                track.position(), track.duration(), track.coverUri(), track.fileUri()));
        }
        return tracks;
    }

    // MARK: State
    /** Also finds the music by the IDs that it had in the old library, so a queue keeps playing after logging out */
    public void addOldIds(Library old) {
        for (var track : old.tracks) {
            if (track.localId() != null && !tracksById.containsKey(track.id())
                && tracksById.containsKey(track.localId()))
                tracksById.put(track.id(), Objects.requireNonNull(tracksById.get(track.localId())));
        }
        for (var album : old.albums) {
            var newAlbum = albumsById.get(album.info().localId());
            if (newAlbum != null)
                albumsById.putIfAbsent(album.id(), newAlbum);
        }
        for (var artist : old.artists) {
            var newArtist = artistsById.get(artist.info().localId());
            if (newArtist != null)
                artistsById.putIfAbsent(artist.id(), newArtist);
        }
    }

    public Library withUserData(UserData userData) {
        return new Library(
            artists, albums, tracks, artistsById, albumsById, tracksById, userData, hasAccount, isOnline);
    }

    /** An account is there until the user logs out, and online when the server can be reached with it */
    public Library withServer(boolean hasAccount, boolean isOnline) {
        return new Library(
            artists, albums, tracks, artistsById, albumsById, tracksById, userData, hasAccount, isOnline);
    }

    /** Whether it is the same music, with maybe other likes and playlists */
    public boolean hasSameMusic(@Nullable Library other) {
        return other != null && tracks.equals(other.tracks);
    }

    public UserData userData() {
        return userData;
    }

    public boolean hasAccount() {
        return hasAccount;
    }

    public boolean isOnline() {
        return isOnline;
    }

    /** Whether the track can be played now */
    public boolean isPlayable(Track track) {
        return track.hasFile() || isOnline;
    }

    public boolean isLiked(String id) {
        return userData.likedIds().contains(id);
    }

    public boolean isPinned(String queueId) {
        return userData.pinnedQueueIds().contains(queueId);
    }

    // MARK: Music
    public List<Artist> artists() {
        return artists;
    }

    public List<Album> albums() {
        return albums;
    }

    public List<Track> tracks() {
        return tracks;
    }

    public List<Playlist> playlists() {
        return userData.playlists();
    }

    public @Nullable Artist getArtist(String id) {
        return artistsById.get(id);
    }

    public @Nullable Album getAlbum(String id) {
        return albumsById.get(id);
    }

    public @Nullable Track getTrack(String id) {
        return tracksById.get(id);
    }

    public @Nullable Playlist getPlaylist(String id) {
        return playlists().stream().filter(playlist -> playlist.id().equals(id)).findFirst().orElse(null);
    }

    /** The tracks with these IDs that are in the library */
    public List<Track> getTracks(List<String> ids) {
        return ids.stream().map(this::getTrack).filter(Objects::nonNull).collect(Collectors.toList());
    }

    public Queue toQueue() {
        return new Queue(Queue.TRACKS_ID, tracks);
    }

    public @Nullable Queue getQueue(String id) {
        if (id.equals(Queue.TRACKS_ID))
            return toQueue();
        if (id.equals(Queue.LIKED_ID))
            return new Queue(id, getTracks(userData.likedTrackIds()));
        if (id.equals(Queue.PLAYED_ID))
            return new Queue(id, getTracks(userData.playedTrackIds()));
        if (id.startsWith(Queue.ALBUM_PREFIX)) {
            var album = getAlbum(id.substring(Queue.ALBUM_PREFIX.length()));
            return album != null ? album.toQueue() : null;
        }
        if (id.startsWith(Queue.ARTIST_PREFIX)) {
            var artist = getArtist(id.substring(Queue.ARTIST_PREFIX.length()));
            return artist != null ? artist.toQueue() : null;
        }
        if (id.startsWith(Queue.PLAYLIST_PREFIX)) {
            var playlist = getPlaylist(id.substring(Queue.PLAYLIST_PREFIX.length()));
            return playlist != null ? new Queue(id, getTracks(playlist.trackIds())) : null;
        }
        return null;
    }

    /** The queue with the ID, or all tracks when it doesn't exist or doesn't contain the track */
    public Queue getQueue(String id, String trackId) {
        var queue = getQueue(id);
        return queue != null && queue.indexOf(trackId) != -1 ? queue : toQueue();
    }

    /** All tracks that the user keeps offline, a track can be there more than once */
    public Stream<Track> pinnedTracks() {
        return userData.pinnedQueueIds()
            .stream()
            .map(this::getQueue)
            .filter(Objects::nonNull)
            .flatMap(queue -> queue.tracks().stream());
    }
}

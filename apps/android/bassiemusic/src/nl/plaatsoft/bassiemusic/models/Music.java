/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import android.content.ContentUris;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;

public class Music {
    private final long id;
    private final List<String> artists;
    private final String album;
    private final Uri coverUri;
    private final String title;
    private final int position;
    private final long duration;
    private final Uri contentUri;

    private Music(long id, List<String> artists, String album, Uri coverUri, String title, int position, long duration,
        Uri contentUri) {
        this.id = id;
        this.artists = artists;
        this.album = album;
        this.coverUri = coverUri;
        this.title = title;
        this.position = position;
        this.duration = duration;
        this.contentUri = contentUri;
    }

    public long getId() {
        return id;
    }

    public List<String> getArtists() {
        return artists;
    }

    public String getAlbum() {
        return album;
    }

    public Uri getCoverUri() {
        return coverUri;
    }

    public String getTitle() {
        return title;
    }

    public int getPosition() {
        return position;
    }

    public long getDuration() {
        return duration;
    }

    public Uri getContentUri() {
        return contentUri;
    }

    public MediaItem toMediaItem() {
        return new MediaItem.Builder()
            .setMediaId(Long.toString(id))
            .setUri(contentUri)
            .setMediaMetadata(new MediaMetadata.Builder()
                    .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                    .setIsPlayable(true)
                    .setIsBrowsable(false)
                    .setTitle(title)
                    .setArtist(String.join(", ", artists))
                    .setAlbumTitle(album)
                    .setArtworkUri(coverUri)
                    .setDurationMs(duration)
                    .build())
            .build();
    }

    public static String formatDuration(long ms) {
        var s = ms / 1000;
        if (s >= 3600) {
            return String.format("%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60);
        } else {
            return String.format("%d:%02d", s / 60, s % 60);
        }
    }

    @SuppressWarnings("StringSplitter")
    public static List<Music> loadMusic(Context context) {
        var musicList = new ArrayList<Music>();

        var columns = new ArrayList<>(
            List.of(MediaStore.Audio.Media._ID, MediaStore.Audio.Media.ARTIST, MediaStore.Audio.Media.ALBUM,
                MediaStore.Audio.Media.TITLE, MediaStore.Audio.Media.DURATION, MediaStore.Audio.Media.ALBUM_ID));
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R)
            columns.add(MediaStore.Audio.Media.CD_TRACK_NUMBER);

        var musicCursor = context.getContentResolver().query(
            MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, columns.toArray(new String[columns.size()]), null, null, null);

        if (musicCursor != null) {
            while (musicCursor.moveToNext()) {
                var id = musicCursor.getLong(musicCursor.getColumnIndex(MediaStore.Audio.Media._ID));
                var contentUri = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id);
                var artist = musicCursor.getString(musicCursor.getColumnIndex(MediaStore.Audio.Media.ARTIST)).trim();
                var album = musicCursor.getString(musicCursor.getColumnIndex(MediaStore.Audio.Media.ALBUM)).trim();
                var title = musicCursor.getString(musicCursor.getColumnIndex(MediaStore.Audio.Media.TITLE)).trim();

                var trackNumber = "1";
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    trackNumber =
                        musicCursor.getString(musicCursor.getColumnIndex(MediaStore.Audio.Media.CD_TRACK_NUMBER));
                }

                var duration = musicCursor.getLong(musicCursor.getColumnIndex(MediaStore.Audio.Media.DURATION));
                var albumId = musicCursor.getLong(musicCursor.getColumnIndex(MediaStore.Audio.Media.ALBUM_ID));
                var coverUri =
                    ContentUris.withAppendedId(Uri.parse("content://media/external/audio/albumart"), albumId);

                var artists = new ArrayList<String>();
                var position = 1;
                if (artist != null && !artist.equals("<unknown>")) {
                    var artistParts = artist.split(",");
                    for (var artistPart : artistParts) {
                        artists.add(artistPart.trim());
                    }

                    if (trackNumber != null) {
                        var trackNumberParts = trackNumber.split("/");
                        if (trackNumberParts.length >= 1) {
                            position = Integer.parseInt(trackNumberParts[0]);
                        }
                    }
                } else {
                    var titleParts = title.split("-");
                    if (titleParts.length >= 2) {
                        artists.add(titleParts[0].trim());

                        var titlePart = 2;
                        try {
                            position = Integer.parseInt(titleParts[1].trim());
                            album = titleParts[0].trim();
                        } catch (Exception exception) {
                            album = titleParts[1].trim();
                            try {
                                position = Integer.parseInt(titleParts[2].trim());
                                titlePart = 3;
                            } catch (Exception exception2) {
                                // The title has no position
                            }
                        }

                        var titleBuilder = new StringBuilder();
                        for (; titlePart < titleParts.length; titlePart++) {
                            titleBuilder.append(titleParts[titlePart].trim());
                            if (titlePart != titleParts.length - 1) {
                                titleBuilder.append(" ");
                            }
                        }
                        title = titleBuilder.toString();
                    }
                }

                if (title.equals("")) {
                    title = album;
                }

                if (artists.size() == 0) {
                    artists.add("Unkown artist");
                }

                musicList.add(new Music(id, artists, album, coverUri, title, position, duration, contentUri));
            }
            musicCursor.close();
        }

        Collections.sort(musicList, (a, b) -> a.getPosition() - b.getPosition());
        Collections.sort(musicList, (a, b) -> a.getAlbum().compareToIgnoreCase(b.getAlbum()));
        Collections.sort(musicList, (a, b) -> a.getArtists().get(0).compareToIgnoreCase(b.getArtists().get(0)));

        return musicList;
    }
}

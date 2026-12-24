/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import android.content.Context;
import android.content.Intent;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.models.Album;
import nl.plaatsoft.bassiemusic.models.Artist;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;

import org.jspecify.annotations.Nullable;

public class ArtistActivity extends DetailActivity {
    private @Nullable Artist artist;

    public static void open(Context context, String artistId) {
        context.startActivity(new Intent(context, ArtistActivity.class).putExtra(EXTRA_ID, artistId));
    }

    /** The covers of artists that open their page */
    public static CoverAdapter<Artist> createAdapter(Context context) {
        return new CoverAdapter<>(artist
            -> new CoverAdapter.Cover(artist.coverUri(), artist.name(),
                context.getResources().getQuantityString(
                    R.plurals.albums_label, artist.albums().size(), artist.albums().size())),
            artist -> open(context, artist.id()));
    }

    @Override
    protected @Nullable Queue showItem(Library library) {
        var oldArtist = artist;
        var artist = library.getArtist(id);
        if (artist == null)
            return null;
        var queue = artist.toQueue();
        if (!artist.equals(oldArtist))
            showArtist(artist, queue);
        this.artist = artist;
        showLikeButton(library, "artist", artist.id());
        return queue;
    }

    private void showArtist(Artist artist, Queue queue) {
        var albums = artist.albums();
        var albumsLabel = getResources().getQuantityString(R.plurals.albums_label, albums.size(), albums.size());
        showHeader(artist.coverUri(), artist.name(), albumsLabel + " - " + getTracksLabel(queue.tracks()), queue);

        addSubheader(getString(R.string.main_albums_tab));
        var albumAdapter = new CoverAdapter<Album>(album
            -> new CoverAdapter.Cover(
                album.coverUri(), album.title(), album.year() != 0 ? String.valueOf(album.year()) : ""),
            album -> AlbumActivity.open(this, album.id()));
        albumAdapter.setItems(albums);
        addAdapter(albumAdapter);

        addSubheader(getString(R.string.main_tracks_tab));
        addTracks(TrackAdapter.Page.ARTIST, queue.tracks(), queue);
    }
}

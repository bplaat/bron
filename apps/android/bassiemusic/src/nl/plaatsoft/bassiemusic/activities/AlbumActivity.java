/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.TreeMap;
import java.util.stream.Collectors;

import android.content.Context;
import android.content.Intent;
import android.view.View;
import android.widget.TextView;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.models.Album;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;

import org.jspecify.annotations.Nullable;

public class AlbumActivity extends DetailActivity {
    private @Nullable Album album;

    public static void open(Context context, String albumId) {
        context.startActivity(new Intent(context, AlbumActivity.class).putExtra(EXTRA_ID, albumId));
    }

    /** The covers of albums that open their page */
    public static CoverAdapter<Album> createAdapter(Context context) {
        return new CoverAdapter<>(album
            -> new CoverAdapter.Cover(album.coverUri(), album.title(), album.artist()),
            album -> open(context, album.id()));
    }

    @Override
    protected @Nullable Queue showItem(Library library) {
        var oldAlbum = album;
        var album = library.getAlbum(id);
        if (album == null)
            return null;
        var queue = album.toQueue();
        if (!album.equals(oldAlbum))
            showAlbum(album, queue);
        this.album = album;
        showLikeButton(library, "album", album.id());
        return queue;
    }

    private void showAlbum(Album album, Queue queue) {
        var tracksLabel = getTracksLabel(album.tracks());
        var header = showHeader(album.coverUri(), album.title(),
            album.year() != 0 ? album.year() + " - " + tracksLabel : tracksLabel, queue);
        var artistButton = (TextView)header.findViewById(R.id.detail_header_artist_button);
        artistButton.setVisibility(View.VISIBLE);
        artistButton.setText(album.artist());
        artistButton.setOnClickListener(v -> ArtistActivity.open(this, album.info().artists().get(0).id()));

        var discs =
            album.tracks().stream().collect(Collectors.groupingBy(Track::disc, TreeMap::new, Collectors.toList()));
        for (var disc : discs.entrySet()) {
            if (discs.size() > 1)
                addSubheader(getString(R.string.album_disc_label, disc.getKey()));
            addTracks(TrackAdapter.Page.ALBUM, disc.getValue(), queue);
        }
    }
}

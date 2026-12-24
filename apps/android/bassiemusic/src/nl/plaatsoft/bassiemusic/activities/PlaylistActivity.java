/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.ArrayList;
import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.PopupMenu;
import androidx.recyclerview.widget.ItemTouchHelper;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.PlaylistDialogs;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.LibraryService;

import org.jspecify.annotations.Nullable;

/** A playlist, or the liked or last played tracks of which the ID is the one of their queue */
public class PlaylistActivity extends DetailActivity {
    private @Nullable Queue queue;
    private @Nullable Playlist playlist;
    private String title = "";
    // The tracks of the playlist that are in the library, by their place in the playlist
    private List<Integer> positions = List.of();

    public static void open(Context context, String queueId) {
        context.startActivity(new Intent(context, PlaylistActivity.class).putExtra(EXTRA_ID, queueId));
    }

    /** The covers of playlists that open their page */
    public static CoverAdapter<Queue> createAdapter(Context context) {
        return new CoverAdapter<>(queue -> {
            var library = LibraryService.getInstance(context).getLibrary();
            var tracks = queue.tracks().size();
            return new CoverAdapter.Cover(getCoverUri(queue),
                library != null ? getTitle(context, library, queue.id()) : "",
                context.getResources().getQuantityString(R.plurals.tracks_label, tracks, tracks));
        }, queue -> open(context, queue.id()));
    }

    public static String getTitle(Context context, Library library, String queueId) {
        if (queueId.equals(Queue.LIKED_ID))
            return context.getString(R.string.playlist_liked_label);
        if (queueId.equals(Queue.PLAYED_ID))
            return context.getString(R.string.playlist_played_label);
        var playlist = getPlaylist(library, queueId);
        return playlist != null ? playlist.name() : "";
    }

    public static Uri getCoverUri(Queue queue) {
        return queue.tracks().isEmpty() ? Uri.EMPTY : queue.tracks().get(0).coverUri();
    }

    private static @Nullable Playlist getPlaylist(Library library, String queueId) {
        return queueId.startsWith(Queue.PLAYLIST_PREFIX)
            ? library.getPlaylist(queueId.substring(Queue.PLAYLIST_PREFIX.length()))
            : null;
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (!id.startsWith(Queue.PLAYLIST_PREFIX))
            return;
        var optionsButton = findViewById(R.id.detail_options_menu_button);
        optionsButton.setVisibility(View.VISIBLE);
        optionsButton.setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_playlist, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(item -> {
                if (playlist != null && item.getItemId() == R.id.menu_playlist_rename)
                    PlaylistDialogs.showRename(this, playlist);
                else if (playlist != null)
                    PlaylistDialogs.showDelete(this, playlist);
                return true;
            });
            optionsMenu.show();
        });
        new ItemTouchHelper(new ReorderCallback()).attachToRecyclerView(findViewById(R.id.detail_list));
    }

    @Override
    protected @Nullable Queue showItem(Library library) {
        var queue = library.getQueue(id);
        if (queue == null)
            return null;
        playlist = getPlaylist(library, id);
        // Also changes when the visible tracks stay the same
        if (playlist != null) {
            var trackIds = playlist.trackIds();
            positions = IntStream.range(0, trackIds.size())
                            .filter(i -> library.getTrack(trackIds.get(i)) != null)
                            .boxed()
                            .collect(Collectors.toList());
        }
        var title = getTitle(this, library, id);
        if (queue.equals(this.queue) && title.equals(this.title))
            return queue;
        this.queue = queue;
        this.title = title;
        showHeader(getCoverUri(queue), title, getTracksLabel(queue.tracks()), queue);
        addTracks(TrackAdapter.Page.PLAYLIST, queue.tracks(), queue);
        return queue;
    }

    @Override
    protected void onTrackMenuItem(Track track, int position, int menuItemId) {
        if (menuItemId != R.id.menu_track_remove_from_playlist) {
            super.onTrackMenuItem(track, position, menuItemId);
        } else if (playlist != null) {
            var trackIds = new ArrayList<>(playlist.trackIds());
            trackIds.remove((int)positions.get(position));
            libraryService.savePlaylist(playlist.withTrackIds(trackIds));
        }
    }

    // MARK: Reordering
    private class ReorderCallback extends ItemTouchHelper.SimpleCallback {
        private int startPosition = RecyclerView.NO_POSITION;
        private int endPosition = RecyclerView.NO_POSITION;

        ReorderCallback() {
            super(ItemTouchHelper.UP | ItemTouchHelper.DOWN, 0);
        }

        @Override
        public int getDragDirs(RecyclerView recyclerView, RecyclerView.ViewHolder holder) {
            return holder instanceof TrackAdapter.ViewHolder ? super.getDragDirs(recyclerView, holder) : 0;
        }

        @Override
        public boolean onMove(
            RecyclerView recyclerView, RecyclerView.ViewHolder holder, RecyclerView.ViewHolder target) {
            if (!(holder.getBindingAdapter() instanceof TrackAdapter adapter)
                || !(target instanceof TrackAdapter.ViewHolder))
                return false;
            if (startPosition == RecyclerView.NO_POSITION)
                startPosition = holder.getBindingAdapterPosition();
            endPosition = target.getBindingAdapterPosition();
            adapter.moveTrack(holder.getBindingAdapterPosition(), endPosition);
            return true;
        }

        @Override
        public void onSwiped(RecyclerView.ViewHolder holder, int direction) {}

        @Override
        public void clearView(RecyclerView recyclerView, RecyclerView.ViewHolder holder) {
            super.clearView(recyclerView, holder);
            if (playlist != null && startPosition != endPosition) {
                var trackIds = new ArrayList<>(playlist.trackIds());
                var trackId = trackIds.remove((int)positions.get(startPosition));
                trackIds.add(positions.get(endPosition), trackId);
                libraryService.savePlaylist(playlist.withTrackIds(trackIds));
            }
            startPosition = RecyclerView.NO_POSITION;
            endPosition = RecyclerView.NO_POSITION;
        }
    }
}

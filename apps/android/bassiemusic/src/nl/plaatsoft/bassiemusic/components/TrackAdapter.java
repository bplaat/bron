/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.ArrayList;
import java.util.List;
import java.util.function.ObjIntConsumer;

import android.text.TextUtils;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.Covers;

import org.jspecify.annotations.Nullable;

public class TrackAdapter extends RecyclerView.Adapter<TrackAdapter.ViewHolder> {
    /** The page that shows the tracks, it already shows the info of itself */
    public static enum Page { LIBRARY, ARTIST, ALBUM, PLAYLIST }

    public static interface OnMenuItemClickListener {
        void onMenuItemClick(Track track, int position, int menuItemId);
    }

    private static final Object STATE_CHANGED = new Object();
    private static final float UNPLAYABLE_ALPHA = 0.4f;

    public static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView position;
        private final ImageView cover;
        private final TextView title;
        private final TextView artists;
        private final TextView album;
        private final TextView duration;
        private final View optionsButton;

        ViewHolder(View view) {
            super(view);
            position = view.findViewById(R.id.track_position);
            cover = view.findViewById(R.id.track_cover);
            title = view.findViewById(R.id.track_title);
            artists = view.findViewById(R.id.track_artists);
            album = view.findViewById(R.id.track_album);
            duration = view.findViewById(R.id.track_duration);
            optionsButton = view.findViewById(R.id.track_options_button);
        }
    }

    private final Page page;
    private final ObjIntConsumer<Track> onTrackClick;
    private final OnMenuItemClickListener onMenuItemClick;
    private @Nullable Library library;
    private List<Track> tracks = List.of();
    private String selectedId = "";

    /** The listeners are called with the position of the track in the list */
    public TrackAdapter(Page page, ObjIntConsumer<Track> onTrackClick, OnMenuItemClickListener onMenuItemClick) {
        this.page = page;
        this.onTrackClick = onTrackClick;
        this.onMenuItemClick = onMenuItemClick;
    }

    public void setTracks(List<Track> tracks) {
        this.tracks = tracks;
        notifyDataSetChanged();
    }

    public void moveTrack(int from, int to) {
        var tracks = new ArrayList<>(this.tracks);
        tracks.add(to, tracks.remove(from));
        this.tracks = tracks;
        notifyItemMoved(from, to);
    }

    /** Which tracks can be played and are liked, for the tracks that it already has */
    public void setLibrary(Library library) {
        this.library = library;
        notifyItemRangeChanged(0, tracks.size(), STATE_CHANGED);
    }

    public String getSelectedId() {
        return selectedId;
    }

    public void setSelectedId(String selectedId) {
        var oldSelectedId = this.selectedId;
        this.selectedId = selectedId;
        for (var i = 0; i < tracks.size(); i++) {
            var id = tracks.get(i).id();
            if (id.equals(oldSelectedId) != id.equals(selectedId))
                notifyItemChanged(i, STATE_CHANGED);
        }
    }

    public String getSectionLabel(int position) {
        return FastScroller.getSectionLabel(tracks.get(position).album().artist());
    }

    @Override
    public int getItemCount() {
        return tracks.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var holder =
            new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_track, parent, false));
        if (page == Page.ALBUM) {
            holder.cover.setVisibility(View.GONE);
            holder.album.setVisibility(View.GONE);
        }
        return holder;
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var track = tracks.get(position);
        holder.position.setText(String.valueOf(page == Page.PLAYLIST ? position + 1 : track.position()));
        if (page != Page.ALBUM) {
            Covers.load(track.coverUri(), holder.cover, holder.cover.getLayoutParams().width);
        }
        holder.title.setText(track.title());

        // Only large screens have a column for the album
        var hasAlbumLabel = page == Page.ALBUM || holder.album.getVisibility() == View.VISIBLE;
        var artists = hasAlbumLabel ? track.artist() : track.artist() + " - " + track.album().title();
        holder.artists.setText(track.isCatalog()
                ? holder.itemView.getContext().getString(R.string.library_catalog_track, artists)
                : artists);
        holder.album.setText(track.album().title());

        holder.duration.setText(Track.formatDuration(track.duration()));
        holder.itemView.setOnClickListener(view -> onTrackClick.accept(track, holder.getBindingAdapterPosition()));
        holder.optionsButton.setOnClickListener(
            view -> showOptionsMenu(view, track, holder.getBindingAdapterPosition()));
        bindState(holder, position);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position, List<Object> payloads) {
        // Keep the cover when only the state changes
        if (payloads.isEmpty())
            onBindViewHolder(holder, position);
        else
            bindState(holder, position);
    }

    private void bindState(ViewHolder holder, int position) {
        var track = tracks.get(position);
        holder.itemView.setAlpha(library == null || library.isPlayable(track) ? 1 : UNPLAYABLE_ALPHA);
        var isSelected = track.id().equals(selectedId);
        holder.itemView.setSelected(isSelected);
        holder.title.setEllipsize(isSelected ? TextUtils.TruncateAt.MARQUEE : TextUtils.TruncateAt.END);
        holder.artists.setEllipsize(isSelected ? TextUtils.TruncateAt.MARQUEE : TextUtils.TruncateAt.END);
    }

    private void showOptionsMenu(View view, Track track, int position) {
        var optionsMenu = new PopupMenu(view.getContext(), view, Gravity.TOP | Gravity.RIGHT);
        optionsMenu.getMenuInflater().inflate(R.menu.options_track, optionsMenu.getMenu());
        var menu = optionsMenu.getMenu();
        menu.findItem(R.id.menu_track_album).setVisible(page != Page.ALBUM);
        menu.findItem(R.id.menu_track_artist).setVisible(page != Page.ARTIST);
        menu.findItem(R.id.menu_track_like)
            .setVisible(track.isOnServer())
            .setTitle(library != null && library.isLiked(track.id()) ? R.string.unlike_button : R.string.like_button);
        menu.findItem(R.id.menu_track_add_to_playlist).setVisible(track.isOnServer());
        menu.findItem(R.id.menu_track_remove_from_playlist).setVisible(page == Page.PLAYLIST);
        optionsMenu.setOnMenuItemClickListener(item -> {
            onMenuItemClick.onMenuItemClick(track, position, item.getItemId());
            return true;
        });
        optionsMenu.show();
    }
}

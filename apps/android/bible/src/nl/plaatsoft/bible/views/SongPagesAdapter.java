/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import java.util.List;
import java.util.Objects;

import android.graphics.Typeface;
import android.view.ViewGroup;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.models.Song;
import nl.plaatsoft.bible.models.SongBundle;
import nl.plaatsoft.bible.services.SongBundleService;

public class SongPagesAdapter extends RecyclerView.Adapter<SongPagesAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final SongView songView;

        ViewHolder(SongView songView) {
            super(songView);
            this.songView = songView;
        }
    }

    private final SongBundleService songBundleService = SongBundleService.getInstance();
    private String songBundlePath = "";
    private List<Song> songs = List.of();
    private Typeface typeface = Typeface.create(Typeface.SERIF, Typeface.NORMAL);
    private int bottomInset;
    private int pendingPosition = -1;
    private int pendingScrollY;

    public void setSongBundle(SongBundle songBundle) {
        if (songBundle.path().equals(songBundlePath))
            return;
        songBundlePath = songBundle.path();
        songs = songBundle.songs();
        notifyDataSetChanged();
    }

    public void setTypeface(Typeface typeface) {
        this.typeface = typeface;
        notifyDataSetChanged();
    }

    public void setBottomInset(int bottomInset) {
        if (this.bottomInset == bottomInset)
            return;
        this.bottomInset = bottomInset;
        notifyDataSetChanged();
    }

    public Song getSong(int position) {
        return songs.get(position);
    }

    public int indexOf(String songNumber) {
        for (var i = 0; i < songs.size(); i++) {
            if (songs.get(i).number().equals(songNumber))
                return i;
        }
        return -1;
    }

    // Show the page at this position scrolled to a position when it is bound
    public void setPending(int position, int scrollY) {
        pendingPosition = position;
        pendingScrollY = scrollY;
        notifyItemChanged(position);
    }

    @Override
    public int getItemCount() {
        return songs.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var songView = new SongView(parent.getContext(), null);
        songView.setLayoutParams(new RecyclerView.LayoutParams(
            RecyclerView.LayoutParams.MATCH_PARENT, RecyclerView.LayoutParams.MATCH_PARENT));
        songView.setClipToPadding(false);
        return new ViewHolder(songView);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var song = Objects.requireNonNull(
            songBundleService.readSong(holder.songView.getContext(), songBundlePath, songs.get(position).number()));
        holder.songView.setPaddingRelative(0, 0, 0, bottomInset);
        holder.songView.setTypeface(typeface);
        if (position == pendingPosition) {
            pendingPosition = -1;
            holder.songView.openSong(song, pendingScrollY);
        } else {
            holder.songView.openSong(song, 0);
        }
    }
}

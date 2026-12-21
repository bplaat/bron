/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

import android.text.Spannable;
import android.text.SpannableString;
import android.text.style.BackgroundColorSpan;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.models.Song;

public class SongAdapter extends RecyclerView.Adapter<SongAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView name;

        ViewHolder(View view) {
            super(view);
            name = view.findViewById(R.id.song_name);
        }
    }

    private final Consumer<Song> onSongClick;
    private String searchQuery = "";
    private List<Song> songs = List.of();

    public SongAdapter(Consumer<Song> onSongClick) {
        this.onSongClick = onSongClick;
    }

    public void setSongs(String searchQuery, List<Song> songs) {
        this.searchQuery = searchQuery;
        this.songs = songs;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return songs.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_song, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var song = songs.get(position);
        var songName = song.number() + ". " + song.title();
        var span = new SpannableString(songName);
        var highlightStart = songName.toLowerCase(Locale.ROOT).indexOf(searchQuery.toLowerCase(Locale.ROOT));
        if (highlightStart != -1)
            span.setSpan(new BackgroundColorSpan(holder.itemView.getContext().getColor(R.color.highlight_text_color)),
                highlightStart, highlightStart + searchQuery.length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
        holder.name.setText(span);
        holder.itemView.setOnClickListener(view -> onSongClick.accept(song));
    }
}

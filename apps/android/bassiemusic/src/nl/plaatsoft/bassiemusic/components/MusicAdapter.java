/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

import android.text.TextUtils;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.Music;

public class MusicAdapter extends RecyclerView.Adapter<MusicAdapter.ViewHolder> {
    private static final Object SELECTION_CHANGED = new Object();

    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView position;
        private final ImageView cover;
        private final TextView title;
        private final TextView artists;
        private final TextView album;
        private final TextView duration;

        ViewHolder(View view) {
            super(view);
            position = view.findViewById(R.id.music_position);
            cover = view.findViewById(R.id.music_cover);
            title = view.findViewById(R.id.music_title);
            artists = view.findViewById(R.id.music_artists);
            album = view.findViewById(R.id.music_album);
            duration = view.findViewById(R.id.music_duration);
        }
    }

    private final Consumer<Music> onMusicClick;
    private List<Music> music = List.of();
    private int selectedPosition = -1;

    public MusicAdapter(Consumer<Music> onMusicClick) {
        this.onMusicClick = onMusicClick;
    }

    public void setMusic(List<Music> music) {
        this.music = music;
        notifyDataSetChanged();
    }

    public void setSelectedPosition(int selectedPosition) {
        var oldSelectedPosition = this.selectedPosition;
        this.selectedPosition = selectedPosition;
        if (oldSelectedPosition != -1)
            notifyItemChanged(oldSelectedPosition, SELECTION_CHANGED);
        notifyItemChanged(selectedPosition, SELECTION_CHANGED);
    }

    // The first letter of the first artist, which the music is sorted by
    public String getSectionLabel(int position) {
        var artists = music.get(position).getArtists();
        var artist = artists.isEmpty() ? "" : artists.get(0);
        return artist.isEmpty() ? "" : artist.substring(0, artist.offsetByCodePoints(0, 1)).toUpperCase(Locale.ROOT);
    }

    @Override
    public int getItemCount() {
        return music.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_music, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var musicItem = music.get(position);
        var context = holder.itemView.getContext();

        holder.position.setText(String.valueOf(musicItem.getPosition()));
        // Music without album art keeps an empty cover
        FetchImageTask.with(context)
            .load(musicItem.getCoverUri().toString())
            .width(holder.cover.getLayoutParams().width)
            .fadeIn()
            .into(holder.cover)
            .then(image -> {}, exception -> {})
            .fetch();
        holder.title.setText(musicItem.getTitle());

        var artists = String.join(", ", musicItem.getArtists());
        var displayMetrics = context.getResources().getDisplayMetrics();
        if (displayMetrics.widthPixels / displayMetrics.density < 600) {
            holder.artists.setText(artists + " - " + musicItem.getAlbum());
        } else {
            holder.artists.setText(artists);
            holder.album.setText(musicItem.getAlbum());
        }

        holder.duration.setText(Music.formatDuration(musicItem.getDuration()));
        holder.itemView.setOnClickListener(view -> onMusicClick.accept(musicItem));
        bindSelection(holder, position);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position, List<Object> payloads) {
        // Keep the cover when only the selection changes
        if (payloads.isEmpty())
            onBindViewHolder(holder, position);
        else
            bindSelection(holder, position);
    }

    private void bindSelection(ViewHolder holder, int position) {
        var isSelected = position == selectedPosition;
        holder.itemView.setSelected(isSelected);
        holder.title.setEllipsize(isSelected ? TextUtils.TruncateAt.MARQUEE : null);
        holder.artists.setEllipsize(isSelected ? TextUtils.TruncateAt.MARQUEE : null);
    }
}

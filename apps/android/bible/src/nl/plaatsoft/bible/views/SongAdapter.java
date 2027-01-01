/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

import android.text.Spannable;
import android.text.SpannableString;
import android.text.style.BackgroundColorSpan;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.models.Song;

public class SongAdapter extends ItemAdapter<Song> {
    private final Signal<String> searchQuery = signal("");

    private final Consumer<Song> onSongClick;

    public SongAdapter(Consumer<Song> onSongClick) {
        super(Song::id);
        this.onSongClick = onSongClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Song> song) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.item_song, parent, false);
        var highlightColor = parent.getContext().getColor(R.color.highlight_text_color);
        text(view.findViewById(R.id.song_name), () -> {
            var query = searchQuery.get();
            var songName = song.get().number() + ". " + song.get().title();
            var span = new SpannableString(songName);
            var highlightStart = songName.toLowerCase(Locale.ROOT).indexOf(query.toLowerCase(Locale.ROOT));
            if (highlightStart != -1)
                span.setSpan(new BackgroundColorSpan(highlightColor), highlightStart, highlightStart + query.length(),
                    Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            return span;
        });
        view.setOnClickListener(v -> onSongClick.accept(song.peek()));
        return view;
    }

    public void setSongs(String searchQuery, List<Song> songs) {
        batch(() -> {
            this.searchQuery.set(searchQuery);
            submit(songs);
        });
    }
}

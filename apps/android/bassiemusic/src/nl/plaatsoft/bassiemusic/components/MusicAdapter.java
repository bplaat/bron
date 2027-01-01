/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.Locale;
import java.util.function.Consumer;

import android.text.TextUtils;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.Music;

public class MusicAdapter extends ItemAdapter<Music> {
    private final Signal<Long> selectedId = signal(-1L);

    private final Consumer<Music> onMusicClick;

    public MusicAdapter(Consumer<Music> onMusicClick) {
        super(Music::getId);
        this.onMusicClick = onMusicClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Music> music) {
        var context = parent.getContext();
        var view = LayoutInflater.from(context).inflate(R.layout.item_music, parent, false);
        text(view.findViewById(R.id.music_position), () -> String.valueOf(music.get().getPosition()));
        // Music without album art keeps an empty cover
        bind(view.<ImageView>findViewById(R.id.music_cover),
            (cover, coverUri)
                -> FetchImageTask.with(context)
                    .load(coverUri)
                    .width(cover.getLayoutParams().width)
                    .fadeIn()
                    .into(cover)
                    .then(image -> {}, exception -> {})
                    .fetch(),
            () -> music.get().getCoverUri().toString());
        TextView title = view.findViewById(R.id.music_title);
        text(title, () -> music.get().getTitle());

        TextView artists = view.findViewById(R.id.music_artists);
        var displayMetrics = context.getResources().getDisplayMetrics();
        if (displayMetrics.widthPixels / displayMetrics.density < 600) {
            text(artists, () -> String.join(", ", music.get().getArtists()) + " - " + music.get().getAlbum());
        } else {
            text(artists, () -> String.join(", ", music.get().getArtists()));
            text(view.findViewById(R.id.music_album), () -> music.get().getAlbum());
        }
        text(view.findViewById(R.id.music_duration), () -> Music.formatDuration(music.get().getDuration()));
        view.setOnClickListener(v -> onMusicClick.accept(music.peek()));

        var isSelected = computed(() -> music.get().getId() == selectedId.get());
        bind(view, View::setSelected, isSelected);
        bind(title, TextView::setEllipsize, () -> isSelected.get() ? TextUtils.TruncateAt.MARQUEE : null);
        bind(artists, TextView::setEllipsize, () -> isSelected.get() ? TextUtils.TruncateAt.MARQUEE : null);
        return view;
    }

    /// Highlights the music that plays
    public void setSelected(Music music) {
        selectedId.set(music.getId());
    }

    // The first letter of the first artist, which the music is sorted by
    public String getSectionLabel(int position) {
        var artists = getItems().get(position).getArtists();
        var artist = artists.isEmpty() ? "" : artists.get(0);
        return artist.isEmpty() ? "" : artist.substring(0, artist.offsetByCodePoints(0, 1)).toUpperCase(Locale.ROOT);
    }
}

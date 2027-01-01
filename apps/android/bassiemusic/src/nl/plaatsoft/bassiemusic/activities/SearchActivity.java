/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;
import java.util.Locale;
import java.util.stream.Collectors;

import android.content.res.Configuration;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.MusicAdapter;
import nl.plaatsoft.bassiemusic.models.Music;

import org.jspecify.annotations.Nullable;

public class SearchActivity extends BaseActivity {
    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_search);

        findViewById(R.id.search_back_button).setOnClickListener(v -> { finish(); });

        var music = Music.loadMusic(this);

        var startPage = (ScrollView)findViewById(R.id.search_start_page);
        var searchList = (RecyclerView)findViewById(R.id.search_music_page);
        var emptyPage = (ScrollView)findViewById(R.id.search_empty_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), startPage, searchList, emptyPage);

        var searchAdapter = new MusicAdapter(musicItem -> {
            setResult(RESULT_OK, getIntent().putExtra("id", musicItem.getId()));
            finish();
        });
        searchList.setAdapter(searchAdapter);

        EditText searchInput = findViewById(R.id.search_input);
        searchInput.setOnEditorActionListener((TextView view, int actionId, KeyEvent event) -> {
            if (actionId == EditorInfo.IME_ACTION_SEARCH)
                return getResources().getConfiguration().orientation == Configuration.ORIENTATION_PORTRAIT;
            return false;
        });
        var query = signal("");
        input(searchInput, query);
        findViewById(R.id.search_clear_button).setOnClickListener(view -> query.set(""));
        findViewById(R.id.search_empty_hero_button).setOnClickListener(view -> query.set(""));

        var search = computed(() -> query.get().toLowerCase(Locale.ROOT));
        var results = computed(() -> {
            var text = search.get();
            if (text.isEmpty())
                return List.<Music>of();
            return music.stream()
                .filter(musicItem
                    -> String.join(", ", musicItem.getArtists()).toLowerCase(Locale.ROOT).contains(text)
                        || musicItem.getAlbum().toLowerCase(Locale.ROOT).contains(text)
                        || musicItem.getTitle().toLowerCase(Locale.ROOT).contains(text))
                .collect(Collectors.toList());
        });
        effect(() -> {
            searchAdapter.submit(results.get());
            searchList.scrollToPosition(0);
        });
        visible(startPage, () -> search.get().isEmpty());
        visible(searchList, () -> !search.get().isEmpty() && !results.get().isEmpty());
        visible(emptyPage, () -> !search.get().isEmpty() && results.get().isEmpty());
    }
}

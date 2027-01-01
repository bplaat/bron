/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.activities;

import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;
import java.util.Locale;

import android.content.Intent;
import android.os.Bundle;
import android.widget.ScrollView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Computed;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.Settings;
import nl.plaatsoft.bible.models.SearchVerse;
import nl.plaatsoft.bible.models.Song;
import nl.plaatsoft.bible.services.BibleService;
import nl.plaatsoft.bible.services.SongBundleService;
import nl.plaatsoft.bible.views.SearchVerseAdapter;
import nl.plaatsoft.bible.views.SongAdapter;

import org.jspecify.annotations.Nullable;

public class SearchActivity extends BaseActivity {
    public static final String BOOK = "book_key";
    public static final String CHAPTER = "chapter_number";
    public static final String HIGHLIGHT_VERSE = "highlight_verse";
    public static final String SONG = "song_number";
    private static final int MIN_QUERY_LENGTH = 3;
    private static final int MAX_RESULTS = 25;

    private final Signal<String> query = signal("");

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_search);
        ScrollView startPage = findViewById(R.id.search_start_page);
        RecyclerView resultsPage = findViewById(R.id.search_results_page);
        ScrollView emptyPage = findViewById(R.id.search_empty_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), startPage, resultsPage, emptyPage);

        // Back and clear buttons
        findViewById(R.id.search_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.search_clear_button).setOnClickListener(view -> query.set(""));
        findViewById(R.id.search_empty_hero_button).setOnClickListener(view -> query.set(""));
        input(findViewById(R.id.search_input), query);

        // Results of the open bible or song bundle
        var search = computed(() -> {
            var text = query.get().toLowerCase(Locale.ROOT);
            return text.length() >= MIN_QUERY_LENGTH ? text : "";
        });
        Computed<Integer> resultCount;
        var openType = settings.getOpenType();
        if (openType == Settings.OPEN_TYPE_BIBLE) {
            var adapter = new SearchVerseAdapter(settings.getFontTypeface(),
                searchVerse
                -> finishWithResult(getIntent()
                        .putExtra(BOOK, searchVerse.book())
                        .putExtra(CHAPTER, searchVerse.chapter())
                        .putExtra(HIGHLIGHT_VERSE, searchVerse.verse().id())));
            resultsPage.setAdapter(adapter);
            var verses =
                computed(()
                             -> search.get().isEmpty() ? List.<SearchVerse>of()
                                                       : BibleService.getInstance().searchVerses(
                                                             this, settings.getOpenBible(), search.get(), MAX_RESULTS));
            effect(() -> {
                if (!verses.get().isEmpty())
                    adapter.setSearchVerses(search.get(), verses.get());
            });
            resultCount = computed(() -> verses.get().size());
        } else if (openType == Settings.OPEN_TYPE_SONG_BUNDLE) {
            var adapter = new SongAdapter(song -> finishWithResult(getIntent().putExtra(SONG, song)));
            resultsPage.setAdapter(adapter);
            var songs =
                computed(()
                             -> search.get().isEmpty() ? List.<Song>of()
                                                       : SongBundleService.getInstance().searchSongs(this,
                                                             settings.getOpenSongBundle(), search.get(), MAX_RESULTS));
            effect(() -> {
                if (!songs.get().isEmpty())
                    adapter.setSongs(search.get(), songs.get());
            });
            resultCount = computed(() -> songs.get().size());
        } else {
            resultCount = computed(() -> 0);
        }

        // Pages
        visible(startPage, () -> search.get().isEmpty());
        visible(resultsPage, () -> !search.get().isEmpty() && resultCount.get() > 0);
        visible(emptyPage, () -> !search.get().isEmpty() && resultCount.get() == 0);
    }

    private void finishWithResult(Intent intent) {
        setResult(RESULT_OK, intent);
        finish();
    }
}

/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.activities;

import java.util.Locale;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.View;
import android.widget.EditText;
import android.widget.ScrollView;
import androidx.recyclerview.widget.DividerItemDecoration;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.Settings;
import nl.plaatsoft.bible.services.BibleService;
import nl.plaatsoft.bible.services.SongBundleService;
import nl.plaatsoft.bible.views.SearchVerseAdapter;
import nl.plaatsoft.bible.views.SongAdapter;

import org.jspecify.annotations.Nullable;

public class SearchActivity extends BaseActivity implements TextWatcher {
    public static final String BOOK = "book_key";
    public static final String CHAPTER = "chapter_number";
    public static final String HIGHLIGHT_VERSE = "highlight_verse";
    public static final String SONG = "song_number";

    // Views
    private @SuppressWarnings("null") ScrollView startPage;
    private @SuppressWarnings("null") RecyclerView resultsPage;
    private @SuppressWarnings("null") ScrollView emptyPage;
    private @SuppressWarnings("null") EditText searchInput;

    // State
    private BibleService bibleService = BibleService.getInstance();
    private SongBundleService songBundleService = SongBundleService.getInstance();
    private @Nullable SearchVerseAdapter searchVerseAdapter;
    private @Nullable SongAdapter songAdapter;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_search);
        startPage = findViewById(R.id.search_start_page);
        resultsPage = findViewById(R.id.search_results_page);
        emptyPage = findViewById(R.id.search_empty_page);
        searchInput = findViewById(R.id.search_input);
        useWindowInsets(startPage, resultsPage, emptyPage);

        // Back button
        findViewById(R.id.search_back_button).setOnClickListener(view -> finish());

        // Clear button
        findViewById(R.id.search_clear_button).setOnClickListener(view -> searchInput.setText(""));
        findViewById(R.id.search_empty_hero_button).setOnClickListener(view -> searchInput.setText(""));

        // Search input
        searchInput.addTextChangedListener(this);

        // Results list
        resultsPage.addItemDecoration(new DividerItemDecoration(this, DividerItemDecoration.VERTICAL));
        var openType = settings.getOpenType();
        if (openType == Settings.OPEN_TYPE_BIBLE) {
            searchVerseAdapter = new SearchVerseAdapter(settings.getFontTypeface(),
                searchVerse
                -> finishWithResult(getIntent()
                        .putExtra(BOOK, searchVerse.book())
                        .putExtra(CHAPTER, searchVerse.chapter())
                        .putExtra(HIGHLIGHT_VERSE, searchVerse.verse().id())));
            resultsPage.setAdapter(searchVerseAdapter);
        }
        if (openType == Settings.OPEN_TYPE_SONG_BUNDLE) {
            songAdapter = new SongAdapter(song -> finishWithResult(getIntent().putExtra(SONG, song)));
            resultsPage.setAdapter(songAdapter);
        }
    }

    private void finishWithResult(Intent intent) {
        setResult(Activity.RESULT_OK, intent);
        finish();
    }

    @Override
    public void onTextChanged(@SuppressWarnings("null") CharSequence charSequence, int start, int before, int count) {
        var searchQuery = charSequence.toString().toLowerCase(Locale.ROOT);
        if (searchQuery.length() < 3) {
            openPage(startPage);
            return;
        }

        if (searchVerseAdapter != null) {
            var verses = bibleService.searchVerses(this, settings.getOpenBible(), searchQuery, 25);
            if (verses.size() > 0) {
                searchVerseAdapter.setSearchVerses(searchQuery, verses);
                openPage(resultsPage);
            } else {
                openPage(emptyPage);
            }
        }

        if (songAdapter != null) {
            var songs = songBundleService.searchSongs(this, settings.getOpenSongBundle(), searchQuery, 25);
            if (songs.size() > 0) {
                songAdapter.setSongs(searchQuery, songs);
                openPage(resultsPage);
            } else {
                openPage(emptyPage);
            }
        }
    }

    @Override
    public void beforeTextChanged(
        @SuppressWarnings("null") CharSequence charSequence, int start, int count, int after) {}

    @Override
    public void afterTextChanged(@SuppressWarnings("null") Editable editable) {}

    private void openPage(View page) {
        startPage.setVisibility(page.equals(startPage) ? View.VISIBLE : View.GONE);
        resultsPage.setVisibility(page.equals(resultsPage) ? View.VISIBLE : View.GONE);
        emptyPage.setVisibility(page.equals(emptyPage) ? View.VISIBLE : View.GONE);
    }
}

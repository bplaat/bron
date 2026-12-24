/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.List;
import java.util.Objects;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import java.util.stream.Collectors;

import android.app.Activity;
import android.content.Intent;
import android.content.res.Configuration;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.CoverGridLayoutManager;
import nl.plaatsoft.bassiemusic.components.SectionHeaderAdapter;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.models.Album;
import nl.plaatsoft.bassiemusic.models.Artist;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.SearchQuery;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.LibraryService;

import org.jspecify.annotations.Nullable;

public class SearchActivity extends BaseActivity {
    private static final int MAX_TRACKS = 5;

    private final Consumer<Library> libraryListener = this::onLibraryChanged;
    private final TrackAdapter trackAdapter = new TrackAdapter(TrackAdapter.Page.LIBRARY, (track, position) -> {
        setResult(Activity.RESULT_OK, new Intent().putExtra("id", track.id()));
        finish();
    }, this::onTrackMenuItem);
    private final CoverAdapter<Artist> artistAdapter = ArtistActivity.createAdapter(this);
    private final CoverAdapter<Album> albumAdapter = AlbumActivity.createAdapter(this);
    private final CoverAdapter<Queue> playlistAdapter = PlaylistActivity.createAdapter(this);
    private final ConcatAdapter adapter = new ConcatAdapter();
    private final Section<Artist> artists =
        new Section<>(R.string.main_artists_tab, artistAdapter, artistAdapter::setItems);
    private final Section<Album> albums = new Section<>(R.string.main_albums_tab, albumAdapter, albumAdapter::setItems);
    private final Section<Track> tracks =
        new Section<>(R.string.main_tracks_tab, trackAdapter, trackAdapter::setTracks);
    private final Section<Queue> playlists =
        new Section<>(R.string.main_playlists_tab, playlistAdapter, playlistAdapter::setItems);
    private final List<Section<?>> sections = List.of(artists, albums, tracks, playlists);
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private @Nullable Library library;
    private SearchQuery shownQuery = SearchQuery.of("");
    private int columns;
    private @SuppressWarnings("null") EditText searchInput;
    private @SuppressWarnings("null") ScrollView startPage;
    private @SuppressWarnings("null") RecyclerView searchList;
    private @SuppressWarnings("null") ScrollView emptyPage;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_search);

        findViewById(R.id.search_back_button).setOnClickListener(v -> { finish(); });

        startPage = findViewById(R.id.search_start_page);
        searchList = findViewById(R.id.search_music_page);
        emptyPage = findViewById(R.id.search_empty_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), startPage, searchList, emptyPage);

        // The covers fill one row, of which the length changes with the size of the window
        var layoutManager = new CoverGridLayoutManager(this);
        layoutManager.setSpanSizeLookup(() -> adapter);
        searchList.setLayoutManager(layoutManager);
        searchList.setItemAnimator(null);
        searchList.setAdapter(adapter);
        searchList.addOnLayoutChangeListener((v, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
            if (layoutManager.getSpanCount() != columns) {
                columns = layoutManager.getSpanCount();
                searchList.post(() -> sections.forEach(Section::show));
            }
        });

        searchInput = findViewById(R.id.search_input);
        searchInput.setOnEditorActionListener((TextView view, int actionId, KeyEvent event) -> {
            if (actionId == EditorInfo.IME_ACTION_SEARCH)
                return getResources().getConfiguration().orientation == Configuration.ORIENTATION_PORTRAIT;
            return false;
        });
        searchInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void onTextChanged(
                @SuppressWarnings("null") CharSequence charSequence, int start, int before, int count) {
                search();
            }

            @Override
            public void beforeTextChanged(
                @SuppressWarnings("null") CharSequence charSequence, int start, int count, int after) {}

            @Override
            public void afterTextChanged(@SuppressWarnings("null") Editable editable) {}
        });

        View.OnClickListener clearSearchInput = v -> {
            searchInput.setText("");
        };
        findViewById(R.id.search_clear_button).setOnClickListener(clearSearchInput);
        findViewById(R.id.search_empty_hero_button).setOnClickListener(clearSearchInput);

        LibraryService.getInstance(this).addListener(libraryListener);
    }

    @Override
    public void onDestroy() {
        LibraryService.getInstance(this).removeListener(libraryListener);
        executor.shutdown();
        super.onDestroy();
    }

    private void onLibraryChanged(Library library) {
        this.library = library;
        trackAdapter.setLibrary(library);
        search();
    }

    // Searches in the background, because the library can be large
    private void search() {
        var library = this.library;
        if (library == null)
            return;
        var query = SearchQuery.of(searchInput.getText().toString());
        if (query.isEmpty()) {
            showResults(query, List.of(), List.of(), List.of(), List.of());
            return;
        }
        executor.execute(() -> {
            var artists = query.find(library.artists(), Artist::name);
            var albums = query.find(library.albums(), album -> album.title() + " " + album.artist());
            var tracks = query.find(
                library.tracks(), track -> track.title() + " " + track.artist() + " " + track.album().title());
            var playlists = query.find(library.playlists(), Playlist::name)
                                .stream()
                                .map(playlist -> library.getQueue(playlist.queueId()))
                                .filter(Objects::nonNull)
                                .collect(Collectors.toList());
            runOnUiThread(() -> {
                // The user already typed further
                if (query.equals(SearchQuery.of(searchInput.getText().toString())))
                    showResults(query, artists, albums, tracks, playlists);
            });
        });
    }

    private void showResults(
        SearchQuery query, List<Artist> artists, List<Album> albums, List<Track> tracks, List<Queue> playlists) {
        var isNewQuery = !query.equals(shownQuery);
        shownQuery = query;
        if (isNewQuery)
            sections.forEach(section -> section.isExpanded = false);
        this.artists.setItems(artists);
        this.albums.setItems(albums);
        this.tracks.setItems(tracks);
        this.playlists.setItems(playlists);

        var hasResults = adapter.getItemCount() > 0;
        startPage.setVisibility(query.isEmpty() ? View.VISIBLE : View.GONE);
        searchList.setVisibility(hasResults ? View.VISIBLE : View.GONE);
        emptyPage.setVisibility(!query.isEmpty() && !hasResults ? View.VISIBLE : View.GONE);
        if (isNewQuery)
            searchList.scrollToPosition(0);
    }

    /** The results of one type, only the best ones are shown until the user wants to see all */
    private class Section<T> {
        private final SectionHeaderAdapter headerAdapter;
        private final boolean hasCovers;
        private final Consumer<List<T>> setShownItems;
        private List<T> items = List.of();
        private boolean isExpanded = false;

        Section(int titleId, RecyclerView.Adapter<?> itemAdapter, Consumer<List<T>> setShownItems) {
            headerAdapter = new SectionHeaderAdapter(titleId, () -> {
                isExpanded = true;
                show();
            });
            hasCovers = itemAdapter instanceof CoverAdapter;
            this.setShownItems = setShownItems;
            adapter.addAdapter(headerAdapter);
            adapter.addAdapter(itemAdapter);
        }

        void setItems(List<T> items) {
            this.items = items;
            show();
        }

        void show() {
            var limit = hasCovers ? Math.max(columns, 1) : MAX_TRACKS;
            var hasMore = !isExpanded && items.size() > limit;
            headerAdapter.setState(!items.isEmpty(), hasMore);
            setShownItems.accept(hasMore ? items.subList(0, limit) : items);
        }
    }
}

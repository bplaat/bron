/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.function.IntFunction;
import java.util.stream.Collectors;
import java.util.stream.Stream;

import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.view.animation.AnimationUtils;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;
import androidx.viewpager2.widget.ViewPager2;

import nl.plaatsoft.android.alerts.RatingAlert;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.TabLayout;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.CoverGridLayoutManager;
import nl.plaatsoft.bassiemusic.components.FastScroller;
import nl.plaatsoft.bassiemusic.components.PlaylistDialogs;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.components.ViewsAdapter;
import nl.plaatsoft.bassiemusic.models.Album;
import nl.plaatsoft.bassiemusic.models.Artist;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.services.MediaStoreReader;

import org.jspecify.annotations.Nullable;

public class MainActivity extends PlayerActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int TRACKS_PAGE = 2;
    private static final int PLAYLISTS_PAGE = 3;
    private static final int MAX_RECYCLED_ROWS = 24;

    private final ActivityResultLauncher<Intent> searchLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), this::onSearchClosed);
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final ActivityResultLauncher<String> storagePermissionLauncher =
        registerForActivityResult(new ActivityResultContracts.RequestPermission(), this::onStoragePermissionResult);

    private int oldLanguage = -1;
    private int oldTheme = -1;
    private boolean oldFastScroll;

    private Handler handler = new Handler(Looper.getMainLooper());
    private @SuppressWarnings("null") LinearLayout musicPage;
    private @SuppressWarnings("null") LinearLayout emptyPage;
    private @SuppressWarnings("null") LinearLayout accessPage;

    private final CoverAdapter<Artist> artistAdapter = ArtistActivity.createAdapter(this);
    private final CoverAdapter<Album> albumAdapter = AlbumActivity.createAdapter(this);
    private final TrackAdapter trackAdapter =
        new TrackAdapter(TrackAdapter.Page.LIBRARY, (track, position) -> playTrack(track.id()), this::onTrackMenuItem);
    private final CoverAdapter<Queue> playlistAdapter = PlaylistActivity.createAdapter(this);
    private @Nullable Library shownLibrary;
    private Queue queue = new Queue("", List.of());
    private @SuppressWarnings("null") ViewPager2 pager;
    private @SuppressWarnings("null") RecyclerView trackList;
    private @SuppressWarnings("null") ImageButton shuffleButton;
    private @SuppressWarnings("null") ImageButton syncButton;
    private final Runnable syncListener = this::onSyncChanged;
    private boolean hasAccount;
    // Whether the user asked for the sync, else its errors are only shown in the settings
    private boolean isSyncAsked = false;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        hasAccount = Session.getInstance(this).getLogin() != null;

        // On back handler
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                moveTaskToBack(false);
            }
        });

        // Pages
        musicPage = (LinearLayout)findViewById(R.id.main_music_page);
        emptyPage = (LinearLayout)findViewById(R.id.main_empty_page);
        accessPage = (LinearLayout)findViewById(R.id.main_access_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.main_music_player),
            findViewById(R.id.main_empty_scroll), findViewById(R.id.main_access_scroll));

        // Music page
        connectMusicPlayer(findViewById(R.id.main_music_player));

        pager = findViewById(R.id.main_music_pager);
        trackList = createList(new LinearLayoutManager(this), trackAdapter, trackAdapter::getSectionLabel);
        // Jump to the playing track instantly, the item animator animates the rows to their new place
        trackList.setItemAnimator(null);
        // Keep a screen full of rows, so a jump to another track doesn't inflate them again
        trackList.getRecycledViewPool().setMaxRecycledViews(0, MAX_RECYCLED_ROWS);

        // Keep all lists, so they stay where they are scrolled to
        var pages = new ArrayList<View>(
            List.of(createList(new CoverGridLayoutManager(this), artistAdapter, artistAdapter::getSectionLabel),
                createList(new CoverGridLayoutManager(this), albumAdapter, albumAdapter::getSectionLabel), trackList));
        var tabs = (TabLayout)findViewById(R.id.main_music_tabs);
        if (hasAccount)
            pages.add(createPlaylistsPage());
        else
            tabs.removeViewAt(PLAYLISTS_PAGE);
        pager.setOffscreenPageLimit(pages.size() - 1);
        pager.setAdapter(new ViewsAdapter(pages));
        tabs.setOnTabSelectedListener(pager::setCurrentItem);
        pager.registerOnPageChangeCallback(new ViewPager2.OnPageChangeCallback() {
            @Override
            public void onPageScrolled(int position, float positionOffset, int positionOffsetPixels) {
                tabs.setScrollPosition(position, positionOffset);
            }
        });

        shuffleButton = findViewById(R.id.main_music_shuffle_button);
        onShuffleModeChanged(settings.isShuffling());
        shuffleButton.setOnClickListener(v -> {
            if (!queue.tracks().isEmpty())
                play(queue, queue.randomIndex());
        });
        shuffleButton.setOnLongClickListener(v -> {
            if (controller != null)
                controller.setShuffleModeEnabled(!controller.getShuffleModeEnabled());
            return true;
        });

        syncButton = findViewById(R.id.main_music_sync_button);
        syncButton.setVisibility(hasAccount ? View.VISIBLE : View.GONE);
        syncButton.setOnClickListener(v -> {
            isSyncAsked = true;
            libraryService.sync().run();
        });
        libraryService.sync().addListener(syncListener);

        findViewById(R.id.main_music_search_button).setOnClickListener(v -> {
            searchLauncher.launch(new Intent(this, SearchActivity.class));
        });

        findViewById(R.id.main_music_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_music, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Empty page
        View.OnClickListener refreshEmptyOnClick = v -> libraryService.load();
        findViewById(R.id.main_empty_refresh_button).setOnClickListener(refreshEmptyOnClick);
        findViewById(R.id.main_empty_hero_button).setOnClickListener(refreshEmptyOnClick);
        findViewById(R.id.main_empty_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_others, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Access page
        View.OnClickListener accessOnClick = v -> {
            storagePermissionLauncher.launch(MediaStoreReader.PERMISSION);
        };
        findViewById(R.id.main_access_refresh_button).setOnClickListener(accessOnClick);
        findViewById(R.id.main_access_hero_button).setOnClickListener(accessOnClick);
        findViewById(R.id.main_access_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_others, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        if (savedInstanceState == null)
            libraryService.sync().run();
        if (checkSelfPermission(MediaStoreReader.PERMISSION) == PackageManager.PERMISSION_DENIED) {
            if (savedInstanceState == null)
                storagePermissionLauncher.launch(MediaStoreReader.PERMISSION);
            // The music of the server doesn't need access
            if (!hasAccount) {
                accessPage.setVisibility(View.VISIBLE);
                musicPage.setVisibility(View.GONE);
                // Logging in to a server also shows the music
                connectLibrary();
                return;
            }
        }

        // The names of unknown and various artists change with the language
        if (savedInstanceState != null)
            libraryService.load();
        connectLibrary();
        showAlerts();
    }

    private void showAlerts() {
        // Show rating alert
        RatingAlert.updateAndShow(this, "https://github.com/bplaat/bron");

        // Update from Google Play or show update alert
        UpdateAlert.checkAndShow(this, findViewById(R.id.main_music_player),
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/bassiemusic/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/bassiemusic-android/v%s");
    }

    @Override
    protected void onDestroy() {
        libraryService.sync().removeListener(syncListener);
        super.onDestroy();
    }

    private void onSyncChanged() {
        var sync = libraryService.sync();
        syncButton.setEnabled(!sync.isRunning());
        if (sync.isRunning()) {
            syncButton.startAnimation(AnimationUtils.loadAnimation(this, R.anim.rotate));
            return;
        }
        syncButton.clearAnimation();
        if (isSyncAsked)
            showMessage(sync.getErrorId() != 0 ? sync.getErrorId() : R.string.sync_done_message);
        isSyncAsked = false;
    }

    private View createPlaylistsPage() {
        var page = getLayoutInflater().inflate(R.layout.page_playlists, pager, false);
        var list = (RecyclerView)page.findViewById(R.id.playlists_list);
        list.setLayoutManager(new CoverGridLayoutManager(this));
        list.setAdapter(playlistAdapter);
        page.findViewById(R.id.playlists_create_button)
            .setOnClickListener(v -> PlaylistDialogs.showCreate(this, List.of()));
        return page;
    }

    private static List<Queue> getPlaylists(Library library) {
        return Stream
            .concat(Stream.of(Queue.LIKED_ID, Queue.PLAYED_ID), library.playlists().stream().map(Playlist::queueId))
            .map(library::getQueue)
            .filter(Objects::nonNull)
            .collect(Collectors.toList());
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_reload_music) {
            libraryService.load();
            return true;
        }

        if (item.getItemId() == R.id.menu_options_settings) {
            openSettingsActivity();
            return true;
        }

        return false;
    }

    private void onStoragePermissionResult(boolean granted) {
        if (granted && hasAccount) {
            libraryService.load();
        } else if (granted) {
            accessPage.setVisibility(View.GONE);
            musicPage.setVisibility(View.VISIBLE);
            libraryService.load();
            showAlerts();
        }
    }

    private void onSearchClosed(ActivityResult result) {
        var data = result.getData();
        if (result.getResultCode() != RESULT_OK || data == null)
            return;
        var trackId = Objects.requireNonNull(data.getStringExtra("id"));
        handler.post(() -> playTrack(trackId));
    }

    private void onSettingsClosed() {
        // The settings are unknown when this activity was destroyed in the meantime
        if (oldLanguage == -1 || oldTheme == -1)
            return;
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        var themeChanged = oldTheme != settings.getTheme();
        var fastScrollChanged = oldFastScroll != settings.isFastScroll();
        if (languageChanged || themeChanged || fastScrollChanged)
            handler.post(() -> recreate());
    }

    private void openSettingsActivity() {
        oldLanguage = settings.getLanguage();
        oldTheme = settings.getTheme();
        oldFastScroll = settings.isFastScroll();
        settingsLauncher.launch(new Intent(this, SettingsActivity.class));
    }

    private RecyclerView createList(
        LinearLayoutManager layoutManager, RecyclerView.Adapter<?> adapter, IntFunction<String> sectionLabel) {
        var list = (RecyclerView)getLayoutInflater().inflate(R.layout.page_list, pager, false);
        list.setLayoutManager(layoutManager);
        list.setAdapter(adapter);
        if (settings.isFastScroll())
            FastScroller.attach(list, sectionLabel);
        return list;
    }

    @Override
    protected void onLibraryChanged(Library library) {
        // The user logged in or out
        if (library.hasAccount() != hasAccount) {
            handler.post(this::recreate);
            return;
        }
        if (accessPage.getVisibility() == View.VISIBLE)
            return;
        var isFirst = queue.tracks().isEmpty();
        queue = library.toQueue();
        if (!library.hasSameMusic(shownLibrary)) {
            artistAdapter.setItems(library.artists());
            albumAdapter.setItems(library.albums());
            trackAdapter.setTracks(library.tracks());
        }
        trackAdapter.setLibrary(library);
        if (shownLibrary == null || !library.hasSameMusic(shownLibrary)
            || !library.userData().equals(shownLibrary.userData()))
            playlistAdapter.setItems(getPlaylists(library));
        shownLibrary = library;
        musicPage.setVisibility(library.tracks().isEmpty() ? View.GONE : View.VISIBLE);
        emptyPage.setVisibility(library.tracks().isEmpty() ? View.VISIBLE : View.GONE);
        if (isFirst)
            scrollToTrack(getPlayingTrackId());
    }

    @Override
    protected void onPlayingTrackChanged(String trackId) {
        if (trackId.equals(trackAdapter.getSelectedId()))
            return;
        trackAdapter.setSelectedId(trackId);
        scrollToTrack(trackId);
    }

    @Override
    protected void onShuffleModeChanged(boolean isShuffling) {
        shuffleButton.setImageResource(isShuffling ? R.drawable.ic_shuffle_disabled : R.drawable.ic_shuffle);
    }

    @Override
    protected void onPlayerInfoClick() {
        pager.setCurrentItem(TRACKS_PAGE);
        scrollToTrack(getPlayingTrackId());
    }

    // Center the track in the list, unless it is already completely visible
    private void scrollToTrack(String trackId) {
        var position = queue.indexOf(trackId);
        if (position == -1)
            return;
        var layoutManager = (LinearLayoutManager)Objects.requireNonNull(trackList.getLayoutManager());
        var view = layoutManager.findViewByPosition(position);
        if (view != null && layoutManager.isViewPartiallyVisible(view, true, false))
            return;
        var itemHeight = trackList.getChildCount() > 0 ? trackList.getChildAt(0).getHeight() : 0;
        layoutManager.scrollToPositionWithOffset(position, (trackList.getHeight() - itemHeight) / 2);
    }

    private void playTrack(String trackId) {
        var index = queue.indexOf(trackId);
        if (index == -1 || library == null)
            return;
        // Select it right away without scrolling, the list should not move under the finger
        if (library.isPlayable(queue.tracks().get(index)))
            trackAdapter.setSelectedId(trackId);
        playTrack(queue, queue.tracks().get(index), index);
    }
}

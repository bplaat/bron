/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.List;
import java.util.Objects;

import android.Manifest;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.content.ContextCompat;
import androidx.media3.common.Player;
import androidx.media3.common.util.Util;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import nl.plaatsoft.android.alerts.RatingAlert;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.FastScroller;
import nl.plaatsoft.bassiemusic.components.MusicAdapter;
import nl.plaatsoft.bassiemusic.components.MusicPlayer;
import nl.plaatsoft.bassiemusic.models.Music;
import nl.plaatsoft.bassiemusic.services.PlaybackService;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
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

    private List<Music> music = List.of();
    private @SuppressWarnings("null") ListenableFuture<MediaController> controllerFuture;
    private @Nullable MediaController controller;
    private @SuppressWarnings("null") MusicPlayer musicPlayer;
    private @SuppressWarnings("null") RecyclerView musicList;
    private @SuppressWarnings("null") MusicAdapter musicAdapter;
    private @SuppressWarnings("null") ImageButton musicShuffleButton;

    private int selectedPosition = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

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
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.main_music_music_player),
            findViewById(R.id.main_empty_scroll), findViewById(R.id.main_access_scroll));

        // Music page
        musicPlayer = (MusicPlayer)findViewById(R.id.main_music_music_player);

        musicPlayer.setOnInfoClickListener(() -> scrollToMusic(selectedPosition));

        musicList = findViewById(R.id.main_music_list);
        // Jump to playing music instantly, the item animator animates the rows to their new place
        musicList.setItemAnimator(null);
        // Keep a screen full of rows, so a jump to other music doesn't inflate them again
        musicList.getRecycledViewPool().setMaxRecycledViews(0, MAX_RECYCLED_ROWS);
        musicAdapter = new MusicAdapter(musicItem -> {
            playMusic(musicItem);
            // Select it right away without scrolling, the list should not move under the finger
            selectPlayingMusic(false);
        });
        musicList.setAdapter(musicAdapter);
        if (settings.isFastScroll())
            FastScroller.attach(musicList, musicAdapter::getSectionLabel);

        musicShuffleButton = findViewById(R.id.main_music_shuffle_button);
        updateShuffleButton(settings.isShuffling());
        musicShuffleButton.setOnClickListener(v -> playMusic(music.get((int)(Math.random() * music.size()))));
        musicShuffleButton.setOnLongClickListener(v -> {
            if (controller != null)
                controller.setShuffleModeEnabled(!controller.getShuffleModeEnabled());
            return true;
        });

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
        View.OnClickListener refreshEmptyOnClick = v -> {
            musicPage.setVisibility(View.VISIBLE);
            emptyPage.setVisibility(View.GONE);
            loadMusic();
        };
        findViewById(R.id.main_empty_refresh_button).setOnClickListener(refreshEmptyOnClick);
        findViewById(R.id.main_empty_hero_button).setOnClickListener(refreshEmptyOnClick);
        findViewById(R.id.main_empty_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_others, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Access page
        var permission = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
            ? Manifest.permission.READ_MEDIA_AUDIO
            : Manifest.permission.READ_EXTERNAL_STORAGE;
        View.OnClickListener accessOnClick = v -> {
            storagePermissionLauncher.launch(permission);
        };
        findViewById(R.id.main_access_refresh_button).setOnClickListener(accessOnClick);
        findViewById(R.id.main_access_hero_button).setOnClickListener(accessOnClick);
        findViewById(R.id.main_access_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options_others, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        connectController();

        if (checkSelfPermission(permission) == PackageManager.PERMISSION_DENIED) {
            accessPage.setVisibility(View.VISIBLE);
            musicPage.setVisibility(View.GONE);
            storagePermissionLauncher.launch(permission);
            return;
        }

        loadMusic();
        showAlerts();
    }

    public void showAlerts() {
        // Show rating alert
        RatingAlert.updateAndShow(this, "https://github.com/bplaat/bron");

        // Show update alert
        UpdateAlert.checkAndShow(this, musicPlayer,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/bassiemusic/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/bassiemusic/v%s");
    }

    @Override
    public void onDestroy() {
        musicPlayer.release();
        MediaController.releaseFuture(controllerFuture);
        super.onDestroy();
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_reload_music) {
            loadMusic();
            return true;
        }

        if (item.getItemId() == R.id.menu_options_settings) {
            openSettingsActivity();
            return true;
        }

        return false;
    }

    private void onStoragePermissionResult(boolean granted) {
        if (granted) {
            musicPage.setVisibility(View.VISIBLE);
            accessPage.setVisibility(View.GONE);
            loadMusic();
            showAlerts();
        }
    }

    private void onSearchClosed(ActivityResult result) {
        var data = result.getData();
        if (result.getResultCode() != RESULT_OK || data == null)
            return;
        var musicId = data.getLongExtra("id", -1);
        for (var musicItem : music) {
            if (musicItem.getId() == musicId) {
                handler.post(() -> playMusic(musicItem));
                return;
            }
        }
    }

    private void onSettingsClosed() {
        // The settings are unknown when this activity was destroyed in the meantime
        if (oldLanguage == -1 || oldTheme == -1)
            return;
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        var themeChanged = oldTheme != settings.getTheme();
        var fastScrollChanged = oldFastScroll != settings.isFastScroll();
        if (languageChanged || themeChanged || fastScrollChanged) {
            handler.post(() -> recreate());
        }
    }

    private void openSettingsActivity() {
        oldLanguage = settings.getLanguage();
        oldTheme = settings.getTheme();
        oldFastScroll = settings.isFastScroll();
        settingsLauncher.launch(new Intent(this, SettingsActivity.class));
    }

    private void connectController() {
        controllerFuture =
            new MediaController.Builder(this, new SessionToken(this, new ComponentName(this, PlaybackService.class)))
                .buildAsync();
        controllerFuture.addListener(() -> {
            if (controllerFuture.isCancelled())
                return;
            var controller = Futures.getUnchecked(controllerFuture);
            this.controller = controller;
            controller.addListener(new Player.Listener() {
                @Override
                public void onEvents(
                    @SuppressWarnings("null") Player player, @SuppressWarnings("null") Player.Events events) {
                    if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_TIMELINE_CHANGED))
                        selectPlayingMusic(player.getCurrentMediaItemIndex() != selectedPosition);
                    if (events.contains(Player.EVENT_SHUFFLE_MODE_ENABLED_CHANGED))
                        updateShuffleButton(player.getShuffleModeEnabled());
                }
            });
            musicPlayer.setController(controller);
            updatePlaylist();
        }, ContextCompat.getMainExecutor(this));
    }

    private void updateShuffleButton(boolean isShuffling) {
        musicShuffleButton.setImageResource(isShuffling ? R.drawable.ic_shuffle_disabled : R.drawable.ic_shuffle);
    }

    private void loadMusic() {
        music = Music.loadMusic(this);
        musicAdapter.setMusic(music);
        if (music.isEmpty()) {
            musicPage.setVisibility(View.GONE);
            emptyPage.setVisibility(View.VISIBLE);
        }
        updatePlaylist();
    }

    // Give the player the loaded music, the playing music continues when nothing changed. The player
    // prepares it when it starts playing, so there is no media notification before that.
    private void updatePlaylist() {
        if (controller == null || accessPage.getVisibility() == View.VISIBLE)
            return;
        if (!isPlaylistLoaded(controller)) {
            var playingItem = controller.getCurrentMediaItem();
            var playlist = playingItem != null
                ? PlaybackService.createPlaylist(
                      music, Long.parseLong(playingItem.mediaId), controller.getCurrentPosition())
                : PlaybackService.createPlaylist(
                      music, settings.getPlayingMusicId(), settings.getPlayingMusicPosition());
            controller.setMediaItems(playlist.mediaItems, playlist.startIndex, playlist.startPositionMs);
        }
        selectPlayingMusic(true);
    }

    private boolean isPlaylistLoaded(MediaController controller) {
        if (controller.getMediaItemCount() != music.size())
            return false;
        for (var i = 0; i < music.size(); i++) {
            if (!controller.getMediaItemAt(i).mediaId.equals(Long.toString(music.get(i).getId())))
                return false;
        }
        return true;
    }

    // Center the music in the list, unless it is already completely visible
    private void scrollToMusic(int position) {
        var layoutManager = (LinearLayoutManager)Objects.requireNonNull(musicList.getLayoutManager());
        var view = layoutManager.findViewByPosition(position);
        if (view != null && layoutManager.isViewPartiallyVisible(view, true, false))
            return;
        var itemHeight = musicList.getChildCount() > 0 ? musicList.getChildAt(0).getHeight() : 0;
        layoutManager.scrollToPositionWithOffset(position, (musicList.getHeight() - itemHeight) / 2);
    }

    private void selectPlayingMusic(boolean scroll) {
        if (controller == null || controller.getCurrentMediaItemIndex() >= music.size())
            return;
        selectedPosition = controller.getCurrentMediaItemIndex();
        musicAdapter.setSelectedPosition(selectedPosition);
        if (scroll)
            scrollToMusic(selectedPosition);
    }

    private void playMusic(Music musicItem) {
        if (controller == null)
            return;
        controller.seekTo(music.indexOf(musicItem), 0);
        Util.handlePlayButtonAction(controller);
    }
}

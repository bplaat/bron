/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

import android.Manifest;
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
import androidx.recyclerview.widget.DividerItemDecoration;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.alerts.RatingAlert;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.FastScroller;
import nl.plaatsoft.bassiemusic.components.MusicAdapter;
import nl.plaatsoft.bassiemusic.components.MusicPlayer;
import nl.plaatsoft.bassiemusic.models.Music;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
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
    private boolean isShuffling;
    private @SuppressWarnings("null") ArrayList<Long> musicHistory;
    private int musicHistoryCurrent;
    private @SuppressWarnings("null") MusicPlayer musicPlayer;
    private @SuppressWarnings("null") RecyclerView musicList;
    private @SuppressWarnings("null") MusicAdapter musicAdapter;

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
        useWindowInsets(findViewById(R.id.main_music_music_player), findViewById(R.id.main_empty_scroll),
            findViewById(R.id.main_access_scroll));

        // Music page
        musicHistory = new ArrayList<Long>();
        if (savedInstanceState != null && savedInstanceState.getLongArray("music_history") != null
            && savedInstanceState.getInt("music_history_current", -1) != -1) {
            var musicHistoryArray = savedInstanceState.getLongArray("music_history");
            for (var i = 0; i < musicHistoryArray.length; i++) {
                musicHistory.add(musicHistoryArray[i]);
            }
            musicHistoryCurrent = savedInstanceState.getInt("music_history_current");
        } else {
            musicHistoryCurrent = 0;
        }

        musicPlayer = (MusicPlayer)findViewById(R.id.main_music_music_player);

        musicPlayer.setOnInfoClickListener(() -> scrollToMusic(selectedPosition));

        musicPlayer.setOnPreviousListener((boolean inHistory) -> {
            if (inHistory || isShuffling) {
                if (musicHistoryCurrent > 0) {
                    musicHistoryCurrent--;
                    for (var musicItem : music) {
                        if (musicItem.getId() == musicHistory.get(musicHistoryCurrent)) {
                            playMusicByPosition(music.indexOf(musicItem), 0, true, true);
                            return;
                        }
                    }
                } else if (isShuffling) {
                    playMusicByPosition((int)(Math.random() * music.size()));
                }
            } else {
                playMusicByPosition(selectedPosition == 0 ? music.size() - 1 : selectedPosition - 1);
            }
        });

        musicPlayer.setOnNextListener((boolean inHistory) -> {
            if (inHistory || isShuffling) {
                if (musicHistoryCurrent < musicHistory.size() - 1) {
                    musicHistoryCurrent++;
                    for (var musicItem : music) {
                        if (musicItem.getId() == musicHistory.get(musicHistoryCurrent)) {
                            playMusicByPosition(music.indexOf(musicItem), 0, true, true);
                            return;
                        }
                    }
                } else if (isShuffling) {
                    playMusicByPosition((int)(Math.random() * music.size()));
                }
            } else {
                playMusicByPosition(selectedPosition == music.size() - 1 ? 0 : selectedPosition + 1);
            }
        });

        musicList = findViewById(R.id.main_music_list);
        musicList.addItemDecoration(new DividerItemDecoration(this, DividerItemDecoration.VERTICAL));
        // Jump to playing music instantly, the item animator animates the rows to their new place
        musicList.setItemAnimator(null);
        musicAdapter = new MusicAdapter(musicItem -> playMusicByPosition(music.indexOf(musicItem)));
        musicList.setAdapter(musicAdapter);
        if (settings.isFastScroll())
            FastScroller.attach(musicList, musicAdapter::getSectionLabel);

        var musicShuffleButton = (ImageButton)findViewById(R.id.main_music_shuffle_button);
        isShuffling = settings.isShuffling();
        if (isShuffling) {
            musicShuffleButton.setImageResource(R.drawable.ic_shuffle_disabled);
        }
        musicShuffleButton.setOnClickListener(v -> { playMusicByPosition((int)(Math.random() * music.size())); });
        musicShuffleButton.setOnLongClickListener(v -> {
            isShuffling = !isShuffling;
            if (isShuffling) {
                musicShuffleButton.setImageResource(R.drawable.ic_shuffle_disabled);
            } else {
                musicShuffleButton.setImageResource(R.drawable.ic_shuffle);
            }
            settings.setShuffling(isShuffling);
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
            loadMusic(false);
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

        if (checkSelfPermission(permission) == PackageManager.PERMISSION_DENIED) {
            accessPage.setVisibility(View.VISIBLE);
            musicPage.setVisibility(View.GONE);
            storagePermissionLauncher.launch(permission);
            return;
        }

        if (savedInstanceState != null && savedInstanceState.getBoolean("is_music_playing")) {
            loadMusic(true);
        } else {
            loadMusic(false);
        }

        showAlerts();
    }

    public void showAlerts() {
        // Show rating alert
        RatingAlert.updateAndShow(this, SettingsActivity.STORE_PAGE_URL);

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/bassiemusic/bob.toml",
            SettingsActivity.STORE_PAGE_URL);
    }

    @Override
    public void onSaveInstanceState(@SuppressWarnings("null") Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        var musicHistoryArray = new long[musicHistory.size()];
        for (var i = 0; i < musicHistory.size(); i++) {
            musicHistoryArray[i] = musicHistory.get(i);
        }
        savedInstanceState.putLongArray("music_history", musicHistoryArray);
        savedInstanceState.putInt("music_history_current", musicHistoryCurrent);
        savedInstanceState.putBoolean("is_music_playing", musicPlayer.isPlaying());
    }

    @Override
    public void onPause() {
        if (settings.isRememberMusic())
            rememberMusic();
        super.onPause();
    }

    @Override
    public void onDestroy() {
        musicPlayer.release();
        super.onDestroy();
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_reload_music) {
            var isPlaying = musicPlayer.isPlaying();
            if (isPlaying) {
                musicPlayer.pause();
            }
            rememberMusic();
            loadMusic(isPlaying);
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
            loadMusic(false);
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
                handler.post(() -> playMusicByPosition(music.indexOf(musicItem)));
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

    private void rememberMusic() {
        if (selectedPosition != -1) {
            var music = this.music.get(selectedPosition);
            settings.setPlayingMusicId(music.getId());
            settings.setPlayingMusicPosition(musicPlayer.getCurrentPosition());
        }
    }

    private void loadMusic(boolean isAutoPlayed) {
        music = Music.loadMusic(this);
        musicAdapter.setMusic(music);

        if (music.size() == 0) {
            musicPage.setVisibility(View.GONE);
            emptyPage.setVisibility(View.VISIBLE);
        } else {
            var musicId = settings.getPlayingMusicId();
            var isMusicFound = false;
            if (musicId != -1) {
                for (var musicItem : music) {
                    if (musicItem.getId() == musicId) {
                        isMusicFound = true;
                        playMusicByPosition(
                            music.indexOf(musicItem), settings.getPlayingMusicPosition(), isAutoPlayed, false);
                        break;
                    }
                }
            }

            if (!isMusicFound) {
                playMusicByPosition((int)(Math.random() * music.size()), 0, isAutoPlayed, false);
            }
        }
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

    private void playMusicByPosition(int position) {
        playMusicByPosition(position, 0, true, false);
    }

    private void playMusicByPosition(int position, int startPosition, boolean isAutoPlayed, boolean inHistory) {
        selectedPosition = position;
        musicAdapter.setSelectedPosition(position);
        scrollToMusic(position);

        var music = this.music.get(position);
        if (musicHistoryCurrent == musicHistory.size() - 1
            && musicHistory.get(musicHistory.size() - 1) == music.getId()) {
            inHistory = true;
        }
        if (!inHistory) {
            for (int i = musicHistoryCurrent + 1; i < musicHistory.size(); i++) {
                musicHistory.remove(i);
            }
            musicHistory.add(music.getId());
            musicHistoryCurrent = musicHistory.size() - 1;
        }
        musicPlayer.loadMusic(music, startPosition, isAutoPlayed);
    }
}

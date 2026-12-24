/*
 * Copyright (c) 2020-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.Locale;

import android.Manifest;
import android.app.AlertDialog;
import android.content.Context;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.components.PlaylistDialogs;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.LibraryService;

import org.jspecify.annotations.Nullable;

public abstract class BaseActivity extends ComponentActivity {
    private final ActivityResultLauncher<String> permissionLauncher =
        registerForActivityResult(new ActivityResultContracts.RequestPermission(), this::onPermissionResult);
    private @Nullable Queue pinnedQueue;
    protected @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;

    @Override
    protected void attachBaseContext(@SuppressWarnings("null") Context context) {
        super.attachBaseContext(context);
        settings = new Settings(context);

        // Only set the values that differ from the system configuration
        var configuration = new Configuration();
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            var language = settings.getLanguage();
            if (language == Settings.LANGUAGE_ENGLISH)
                configuration.setLocale(Locale.ENGLISH);
            if (language == Settings.LANGUAGE_DUTCH)
                configuration.setLocale(Locale.forLanguageTag("nl"));
        }

        // Android 9 and lower have no system dark mode, follow the battery saver instead
        var theme = settings.getTheme();
        if (theme == Settings.THEME_SYSTEM && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            theme = context.getSystemService(PowerManager.class).isPowerSaveMode() ? Settings.THEME_DARK
                                                                                   : Settings.THEME_LIGHT;
        }
        if (theme != Settings.THEME_SYSTEM) {
            configuration.uiMode =
                theme == Settings.THEME_DARK ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO;
        }
        applyOverrideConfiguration(configuration);
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        EdgeToEdge.enable(this);
        super.onCreate(savedInstanceState);
    }

    /** Handles an item in the options menu of a track */
    protected void onTrackMenuItem(Track track, int position, int menuItemId) {
        var libraryService = LibraryService.getInstance(this);
        var library = libraryService.getLibrary();
        if (menuItemId == R.id.menu_track_album)
            AlbumActivity.open(this, track.album().id());
        if (menuItemId == R.id.menu_track_artist)
            ArtistActivity.open(this, track.album().artists().get(0).id());
        if (menuItemId == R.id.menu_track_like && library != null)
            libraryService.setLiked("track", track.id(), !library.isLiked(track.id()));
        if (menuItemId == R.id.menu_track_add_to_playlist && library != null)
            PlaylistDialogs.showAdd(this, library.playlists(), track);
    }

    // MARK: Offline music
    /** Keeps a queue offline or not anymore, after the questions that are needed for it */
    protected void setPinned(Queue queue, boolean isPinned) {
        if (!isPinned) {
            new AlertDialog.Builder(this)
                .setTitle(R.string.offline_remove_title_label)
                .setMessage(R.string.offline_remove_message)
                .setNegativeButton(R.string.dialog_cancel_button, null)
                .setPositiveButton(R.string.dialog_delete_button,
                    (dialog, which) -> LibraryService.getInstance(this).setPinned(queue, false))
                .show();
            return;
        }
        pinnedQueue = queue;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
            permissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS);
        else if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q)
            permissionLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE);
        else
            onPermissionResult(true);
    }

    // The downloads also work without a notification, but not without storage
    private void onPermissionResult(boolean isGranted) {
        if (pinnedQueue != null && (isGranted || Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q))
            LibraryService.getInstance(this).setPinned(pinnedQueue, true);
        pinnedQueue = null;
    }
}

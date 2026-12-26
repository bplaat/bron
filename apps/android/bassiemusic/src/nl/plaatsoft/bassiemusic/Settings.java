/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic;

import java.util.Objects;

import android.app.LocaleManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;
import android.os.LocaleList;

import nl.plaatsoft.bassiemusic.models.Track;

import org.jspecify.annotations.Nullable;

public class Settings {
    private final Context context;
    private final SharedPreferences prefs;

    public Settings(Context context) {
        this.context = context;
        prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE);

        // Up to version 3.0.0 it was a media store ID
        if (prefs.contains("playing_music_id")) {
            prefs.edit()
                .putString("playing_track_id", Track.mediaStoreId(prefs.getLong("playing_music_id", -1)))
                .remove("playing_music_id")
                .apply();
        }
    }

    // Remember music
    public boolean isRememberMusic() {
        return prefs.getBoolean("remember_music", true);
    }

    public void setRememberMusic(boolean rememberMusic) {
        var prefsEditor = prefs.edit();
        prefsEditor.putBoolean("remember_music", rememberMusic);
        if (!rememberMusic) {
            prefsEditor.remove("playing_track_id");
            prefsEditor.remove("playing_music_position");
        }
        prefsEditor.apply();
    }

    // Fast scroll
    public boolean isFastScroll() {
        return prefs.getBoolean("fast_scroll", true);
    }

    public void setFastScroll(boolean fastScroll) {
        prefs.edit().putBoolean("fast_scroll", fastScroll).apply();
    }

    // Language
    public static final int LANGUAGE_ENGLISH = 0;
    public static final int LANGUAGE_DUTCH = 1;
    public static final int LANGUAGE_SYSTEM = 2;

    public int getLanguage() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            var locales = context.getSystemService(LocaleManager.class).getApplicationLocales();
            if (locales.isEmpty())
                return LANGUAGE_SYSTEM;
            var tag = locales.get(0).getLanguage();
            if (tag.equals("nl"))
                return LANGUAGE_DUTCH;
            return LANGUAGE_ENGLISH;
        }
        return prefs.getInt("language", LANGUAGE_SYSTEM);
    }

    public void setLanguage(int language) {
        if (getLanguage() == language)
            return;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            var localeManager = context.getSystemService(LocaleManager.class);
            if (language == LANGUAGE_ENGLISH)
                localeManager.setApplicationLocales(LocaleList.forLanguageTags("en"));
            else if (language == LANGUAGE_DUTCH)
                localeManager.setApplicationLocales(LocaleList.forLanguageTags("nl"));
            else
                localeManager.setApplicationLocales(LocaleList.getEmptyLocaleList());
        } else {
            prefs.edit().putInt("language", language).apply();
        }
    }

    // Theme
    public static final int THEME_LIGHT = 0;
    public static final int THEME_DARK = 1;
    public static final int THEME_SYSTEM = 2;

    public int getTheme() {
        return prefs.getInt("theme", THEME_SYSTEM);
    }

    public void setTheme(int theme) {
        if (getTheme() == theme)
            return;
        prefs.edit().putInt("theme", theme).apply();
    }

    // Shuffling
    public boolean isShuffling() {
        return prefs.getBoolean("shuffling", false);
    }

    public void setShuffling(boolean shuffling) {
        prefs.edit().putBoolean("shuffling", shuffling).apply();
    }

    // Client ID and secret of the Spotify app of the user, which finds photos of artists
    public @Nullable String getSpotifyClientId() {
        return prefs.getString("spotify_client_id", null);
    }

    public @Nullable String getSpotifyClientSecret() {
        return prefs.getString("spotify_client_secret", null);
    }

    public void setSpotify(@Nullable String clientId, @Nullable String clientSecret) {
        prefs.edit().putString("spotify_client_id", clientId).putString("spotify_client_secret", clientSecret).apply();
    }

    // Last server URL, to log in again
    public String getServerUrl() {
        return Objects.requireNonNull(prefs.getString("server_url", ""));
    }

    public void setServerUrl(String serverUrl) {
        prefs.edit().putString("server_url", serverUrl).apply();
    }

    // Code verifier of an OIDC login that waits in the browser, the app collects the login with it
    public @Nullable String getOidcVerifier() {
        return prefs.getString("oidc_verifier", null);
    }

    public void setOidcVerifier(@Nullable String verifier) {
        prefs.edit().putString("oidc_verifier", verifier).apply();
    }

    // Time of the last sync, or 0
    public long getSyncedAt() {
        return prefs.getLong("synced_at", 0);
    }

    public void setSyncedAt(long syncedAt) {
        prefs.edit().putLong("synced_at", syncedAt).apply();
    }

    // Only download on Wi-Fi
    public boolean isDownloadWifiOnly() {
        return prefs.getBoolean("download_wifi_only", true);
    }

    public void setDownloadWifiOnly(boolean downloadWifiOnly) {
        prefs.edit().putBoolean("download_wifi_only", downloadWifiOnly).apply();
    }

    // Folder that the user picked to download to, or null for the music folder of the device
    public @Nullable Uri getDownloadFolder() {
        var downloadFolder = prefs.getString("download_folder", null);
        return downloadFolder != null ? Uri.parse(downloadFolder) : null;
    }

    public void setDownloadFolder(@Nullable Uri downloadFolder) {
        prefs.edit().putString("download_folder", downloadFolder != null ? downloadFolder.toString() : null).apply();
    }

    // Playing queue ID
    public String getPlayingQueueId() {
        return Objects.requireNonNull(prefs.getString("playing_queue_id", ""));
    }

    public void setPlayingQueueId(String playingQueueId) {
        prefs.edit().putString("playing_queue_id", playingQueueId).apply();
    }

    // Playing track ID
    public String getPlayingTrackId() {
        return Objects.requireNonNull(prefs.getString("playing_track_id", ""));
    }

    public void setPlayingTrackId(String playingTrackId) {
        prefs.edit().putString("playing_track_id", playingTrackId).apply();
    }

    // Playing track position
    public long getPlayingTrackPosition() {
        return prefs.getInt("playing_music_position", 0);
    }

    public void setPlayingTrackPosition(long playingTrackPosition) {
        prefs.edit().putInt("playing_music_position", (int)playingTrackPosition).apply();
    }
}

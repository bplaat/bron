/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import android.app.LocaleManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;
import android.os.LocaleList;

import org.jspecify.annotations.Nullable;

public class Settings {
    private final Context context;
    private final SharedPreferences prefs;

    public Settings(Context context) {
        this.context = context;
        prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE);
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
        prefs.edit().putInt("theme", theme).apply();
    }

    // Notes are shown in a grid or as a list
    public boolean isListView() {
        return prefs.getBoolean("list_view", false);
    }

    public void setListView(boolean listView) {
        prefs.edit().putBoolean("list_view", listView).apply();
    }

    // Last server URL, to sign in again
    public String getServerUrl() {
        var value = prefs.getString("server_url", null);
        return value != null ? value : "";
    }

    public void setServerUrl(String serverUrl) {
        prefs.edit().putString("server_url", serverUrl).apply();
    }

    // Session of the server that is signed in to
    public @Nullable String getToken() {
        return prefs.getString("token", null);
    }

    public @Nullable String getUserId() {
        return prefs.getString("user_id", null);
    }

    public void setSession(@Nullable String token, @Nullable String userId) {
        prefs.edit().putString("token", token).putString("user_id", userId).apply();
    }

    // Code verifier of an OIDC login that waits in the browser, the app collects the login with it
    public @Nullable String getOidcVerifier() {
        return prefs.getString("oidc_verifier", null);
    }

    public void setOidcVerifier(@Nullable String verifier) {
        prefs.edit().putString("oidc_verifier", verifier).apply();
    }

    // The device of this app on the server, which other devices send drops to
    public @Nullable String getDeviceId() {
        return prefs.getString("device_id", null);
    }

    public void setDeviceId(@Nullable String deviceId) {
        prefs.edit().putString("device_id", deviceId).apply();
    }

    public @Nullable String getDeviceName() {
        return prefs.getString("device_name", null);
    }

    public void setDeviceName(String deviceName) {
        prefs.edit().putString("device_name", deviceName).apply();
    }

    // Asked once for the notification permission, Android doesn't show the question again anyway
    public boolean isNotificationsAsked() {
        return prefs.getBoolean("notifications_asked", false);
    }

    public void setNotificationsAsked() {
        prefs.edit().putBoolean("notifications_asked", true).apply();
    }
}

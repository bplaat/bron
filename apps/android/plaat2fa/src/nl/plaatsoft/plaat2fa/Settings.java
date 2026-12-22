/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa;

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
        if (getTheme() == theme)
            return;
        prefs.edit().putInt("theme", theme).apply();
    }

    // App lock
    public boolean isAppLock() {
        return prefs.getBoolean("app_lock", false);
    }

    public void setAppLock(boolean appLock) {
        prefs.edit().putBoolean("app_lock", appLock).apply();
    }

    // Last server URL, to sign in again
    public String getServerUrl() {
        return getString("server_url", "");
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

    private String getString(String key, String fallback) {
        var value = prefs.getString(key, null);
        return value != null ? value : fallback;
    }
}

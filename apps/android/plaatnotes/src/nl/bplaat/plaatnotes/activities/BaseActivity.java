/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.util.Locale;

import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.util.Log;
import android.view.View;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;

import nl.bplaat.plaatnotes.Api;
import nl.bplaat.plaatnotes.Settings;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

public abstract class BaseActivity extends ComponentActivity {
    protected @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;
    protected @SuppressWarnings({"null", "NullAway.Init"}) Api api;

    @Override
    protected void attachBaseContext(@SuppressWarnings("null") Context context) {
        super.attachBaseContext(context);
        settings = new Settings(context);
        api = Api.get(context);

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

    @Override
    protected void onResume() {
        super.onResume();
        if (!api.isLoggedIn() && !(this instanceof LoginActivity))
            openLogin();
    }

    // Show the login, the intent that opened this activity is passed on so a shared file is sent after it
    protected void openLogin() {
        var intent = new Intent(this, LoginActivity.class);
        intent.putExtra(LoginActivity.EXTRA_NEXT, getIntent());
        startActivity(intent);
        finish();
    }

    // Show an error, an expired session goes back to the login
    protected void showError(View view, Exception exception, int messageId) {
        if (Api.isUnauthorized(exception)) {
            api.clearSession();
            openLogin();
            return;
        }
        Log.e(getPackageName(), getString(messageId), exception);
        Snackbar.make(view, messageId, Snackbar.LENGTH_LONG).show();
    }

    protected static int dp(Context context, float value) {
        return (int)(value * context.getResources().getDisplayMetrics().density);
    }
}

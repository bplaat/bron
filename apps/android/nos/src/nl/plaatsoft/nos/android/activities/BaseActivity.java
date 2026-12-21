/*
 * Copyright (c) 2019-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.activities;

import java.util.Locale;

import android.content.Context;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.view.ViewGroup;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

import nl.plaatsoft.nos.android.Settings;

import org.jspecify.annotations.Nullable;

public abstract class BaseActivity extends ComponentActivity {
    protected @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;

    protected boolean forceDarkMode() {
        return false;
    }

    @Override
    public void attachBaseContext(@SuppressWarnings("null") Context context) {
        settings = new Settings(context);
        var language = settings.getLanguage();
        var theme = settings.getTheme();

        // Update configuration
        var configuration = new Configuration(context.getResources().getConfiguration());

        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            if (language == Settings.LANGUAGE_ENGLISH)
                configuration.setLocale(Locale.forLanguageTag("en"));
            if (language == Settings.LANGUAGE_DUTCH)
                configuration.setLocale(Locale.forLanguageTag("nl"));
            // Android formats dates in the default locale
            Locale.setDefault(language == Settings.LANGUAGE_SYSTEM
                    ? Resources.getSystem().getConfiguration().getLocales().get(0)
                    : configuration.getLocales().get(0));
        }

        if (theme == Settings.THEME_LIGHT && !forceDarkMode()) {
            configuration.uiMode |= Configuration.UI_MODE_NIGHT_NO;
            configuration.uiMode &= ~Configuration.UI_MODE_NIGHT_YES;
        }
        if (theme == Settings.THEME_DARK || forceDarkMode()) {
            configuration.uiMode |= Configuration.UI_MODE_NIGHT_YES;
            configuration.uiMode &= ~Configuration.UI_MODE_NIGHT_NO;
        }
        // Set dark mode on when in battery saver mode
        if (theme == Settings.THEME_SYSTEM && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q && !forceDarkMode()) {
            if (((PowerManager)context.getSystemService(Context.POWER_SERVICE)).isPowerSaveMode()) {
                configuration.uiMode |= Configuration.UI_MODE_NIGHT_YES;
                configuration.uiMode &= ~Configuration.UI_MODE_NIGHT_NO;
            } else {
                configuration.uiMode |= Configuration.UI_MODE_NIGHT_NO;
                configuration.uiMode &= ~Configuration.UI_MODE_NIGHT_YES;
            }
        }

        super.attachBaseContext(context.createConfigurationContext(configuration));
    }

    // MARK: Back button
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            onBack();
        }
    };

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
    }

    protected boolean shouldBackOverride() {
        return false;
    }

    protected void onBack() {
        // Default noop
    }

    protected void updateBackListener() {
        backCallback.setEnabled(shouldBackOverride());
    }

    // MARK: Window insets
    protected void useWindowInsets(@Nullable ViewGroup... scrollViews) {
        ViewCompat.setOnApplyWindowInsetsListener(getWindow().getDecorView(), (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars()
                | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime());
            view.setPadding(insets.left, insets.top, insets.right, scrollViews.length > 0 ? 0 : insets.bottom);
            for (var scrollView : scrollViews) {
                if (scrollView != null) {
                    scrollView.setClipToPadding(false);
                    scrollView.setPaddingRelative(0, 0, 0, insets.bottom);
                }
            }
            return windowInsets;
        });
    }
}

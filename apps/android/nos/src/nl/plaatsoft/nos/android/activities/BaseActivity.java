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
            // Android formats dates in the default locale
            Locale.setDefault(language == Settings.LANGUAGE_SYSTEM
                    ? Resources.getSystem().getConfiguration().getLocales().get(0)
                    : configuration.getLocales().get(0));
        }

        // Android 9 and lower have no system dark mode, follow the battery saver instead
        var theme = forceDarkMode() ? Settings.THEME_DARK : settings.getTheme();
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

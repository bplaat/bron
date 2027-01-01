/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

import java.util.Locale;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Context;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;

import nl.plaatsoft.android.signals.Scope;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.Settings;

import org.jspecify.annotations.Nullable;

public abstract class BaseActivity extends ComponentActivity {
    /// Owns the effects of the activity, they stop when it is destroyed
    protected final Scope scope = new Scope();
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

    @Override
    protected void onDestroy() {
        super.onDestroy();
        scope.dispose();
    }

    protected void showProfileDialog() {
        var places = Places.get(this);
        var profiles = places.getProfiles();
        var names = new String[profiles.size()];
        var selected = 0;
        for (var i = 0; i < names.length; i++) {
            names[i] = profiles.get(i).name();
            if (profiles.get(i).id() == places.getProfileId())
                selected = i;
        }
        new AlertDialog.Builder(this)
            .setTitle(R.string.menu_options_profile)
            .setSingleChoiceItems(names, selected,
                (dialog, which) -> {
                    dialog.dismiss();
                    places.setProfile(profiles.get(which).id());
                })
            .show();
    }

    /// Loads the map data, the callback runs in the scope and is skipped when the activity is gone by then
    protected void loadMapData(Consumer<MapData> callback) {
        MapData.load(this, data -> {
            if (!isDestroyed())
                scope.run(() -> callback.accept(data));
        });
    }
}

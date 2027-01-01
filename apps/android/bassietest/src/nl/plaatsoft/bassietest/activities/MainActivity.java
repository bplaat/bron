/*
 * Copyright (c) 2020-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassietest.activities;

import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.nio.charset.StandardCharsets;

import android.animation.AnimatorSet;
import android.animation.ObjectAnimator;
import android.content.Intent;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MenuItem;
import android.widget.PopupMenu;
import android.widget.TextView;
import android.widget.ViewSwitcher;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.android.alerts.RatingAlert;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bassietest.R;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            dataShown.set(false);
        }
    };

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Signal<Boolean> dataShown = signal(false);
    private final Signal<@Nullable String> location = signal(null);
    private int oldLanguage = -1;
    private int oldTheme = -1;
    private boolean dataLoaded = false;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_main);
        ViewSwitcher pageSwitcher = findViewById(R.id.main_page_switcher);
        EdgeToEdgeUtils.applyWindowInsets(
            getWindow(), findViewById(R.id.main_landing_page), findViewById(R.id.main_data_page));
        effect(() -> pageSwitcher.setDisplayedChild(dataShown.get() ? 1 : 0));
        effect(() -> backCallback.setEnabled(dataShown.get()));

        // Fade the location in when it is loaded, as animating the background color would lose the round corners
        TextView locationLabel = findViewById(R.id.main_data_location_label);
        effect(() -> {
            var text = location.get();
            if (text == null)
                return;
            locationLabel.setText(text);
            var set = new AnimatorSet();
            set.playTogether(ObjectAnimator.ofInt(locationLabel.getBackground(), "alpha", 255, 0),
                ObjectAnimator.ofArgb(
                    locationLabel, "textColor", Color.TRANSPARENT, getColor(R.color.primary_text_color)));
            set.setDuration(getResources().getInteger(R.integer.animation_duration));
            set.start();
        });

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Landing action button
        findViewById(R.id.main_landing_hero_button).setOnClickListener(view -> {
            dataShown.set(true);
            if (dataLoaded)
                return;
            dataLoaded = true;

            // Fetch random Unsplash image
            var density = getResources().getDisplayMetrics().density;
            FetchImageTask.with(this)
                .load("https://picsum.photos/" + (int)(320 * density) + "/" + (int)(240 * density))
                .noCache()
                .fadeIn()
                .loadingColor(getColor(R.color.loading_color))
                .into(findViewById(R.id.main_data_random_image))
                .fetch();

            // Fetch IP info
            FetchDataTask.with(this)
                .load("https://ipinfo.io/json")
                .then(data -> {
                    try {
                        var jsonData = new JSONObject(new String(data, StandardCharsets.UTF_8));
                        location.set(jsonData.getString("city") + ", " + jsonData.getString("region"));
                    } catch (JSONException exception) {
                        Log.e(getPackageName(), "Can't parse IP info", exception);
                    }
                })
                .fetch();
        });

        // Show rating alert
        RatingAlert.updateAndShow(this, "https://github.com/bplaat/bron");

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/bassietest/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/bassietest/v%s");
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_settings) {
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    private void onSettingsClosed() {
        if (oldLanguage == -1 || oldTheme == -1)
            return;
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        var themeChanged = oldTheme != settings.getTheme();
        if (languageChanged || themeChanged) {
            handler.post(() -> recreate());
        }
    }
}

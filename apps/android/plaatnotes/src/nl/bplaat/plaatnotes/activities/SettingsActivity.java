/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.time.Instant;
import java.util.function.IntConsumer;
import java.util.stream.IntStream;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.text.format.DateUtils;
import android.util.Log;
import android.view.View;
import android.widget.TextView;
import android.widget.Toast;

import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.Settings;
import nl.bplaat.plaatnotes.Store;
import nl.bplaat.plaatnotes.Sync;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

public class SettingsActivity extends BaseActivity {
    public static final String STORE_PAGE_URL = "https://github.com/bplaat/bron/tree/master/apps/android/plaatnotes";
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";

    private final Runnable onStoreChange = this::updateSync;
    private @SuppressWarnings({"null", "NullAway.Init"}) Store store;
    private int versionButtonClickCounter = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_settings);
        store = Store.get(this);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.settings_scroll));

        // Back button
        findViewById(R.id.settings_back_button).setOnClickListener(view -> finish());

        // Sync
        findViewById(R.id.settings_login_button)
            .setOnClickListener(view -> startActivity(new Intent(this, LoginActivity.class)));
        findViewById(R.id.settings_sync_button).setOnClickListener(view -> Sync.run(this, errorMessage -> {
            Snackbar
                .make(
                    view, errorMessage != null ? errorMessage : R.string.settings_synced_message, Snackbar.LENGTH_SHORT)
                .show();
            updateSync();
        }));
        findViewById(R.id.settings_server_button)
            .setOnClickListener(view -> startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(api.getServerUrl()))));
        findViewById(R.id.settings_logout_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.settings_logout_button)
                .setMessage(R.string.settings_logout_alert_message_label)
                .setPositiveButton(R.string.settings_logout_button,
                    (dialog, which) -> {
                        api.logout();
                        updateSync();
                    })
                .setNegativeButton(R.string.cancel_button, null)
                .show();
        });

        // Language button
        addChoiceButton(R.id.settings_language_button, R.id.settings_language_label, R.string.settings_language_button,
            new int[] {Settings.LANGUAGE_SYSTEM, Settings.LANGUAGE_ENGLISH, Settings.LANGUAGE_DUTCH},
            new int[] {R.string.settings_language_system, R.string.settings_language_english,
                R.string.settings_language_dutch},
            settings.getLanguage(), language -> {
                settings.setLanguage(language);
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU)
                    recreate();
            });

        // Themes button
        addChoiceButton(R.id.settings_theme_button, R.id.settings_theme_label, R.string.settings_theme_button,
            new int[] {Settings.THEME_SYSTEM, Settings.THEME_LIGHT, Settings.THEME_DARK},
            new int[] {Build.VERSION.SDK_INT < Build.VERSION_CODES.Q ? R.string.settings_theme_battery_saver
                                                                     : R.string.settings_theme_system,
                R.string.settings_theme_light, R.string.settings_theme_dark},
            settings.getTheme(), theme -> {
                settings.setTheme(theme);
                recreate();
            });

        // Version button easter egg
        try {
            ((TextView)findViewById(R.id.settings_version_label))
                .setText("v" + getPackageManager().getPackageInfo(getPackageName(), 0).versionName);
        } catch (NameNotFoundException exception) {
            Log.e(getPackageName(), "Can't get app version", exception);
        }
        findViewById(R.id.settings_version_button).setOnClickListener(view -> {
            versionButtonClickCounter++;
            if (versionButtonClickCounter == 8) {
                versionButtonClickCounter = 0;
                Toast.makeText(this, R.string.settings_version_message, Toast.LENGTH_SHORT).show();
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse("https://youtu.be/dQw4w9WgXcQ?t=43")));
            }
        });

        // Rate button
        findViewById(R.id.settings_rate_button).setOnClickListener(view -> {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(STORE_PAGE_URL)));
        });

        // Share button
        findViewById(R.id.settings_share_button).setOnClickListener(view -> {
            var intent = new Intent();
            intent.setAction(Intent.ACTION_SEND);
            intent.setType("text/plain");
            intent.putExtra(
                Intent.EXTRA_TEXT, getResources().getString(R.string.settings_share_message, STORE_PAGE_URL));
            startActivity(Intent.createChooser(intent, null));
        });

        // About button
        findViewById(R.id.settings_about_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.settings_about_alert_title_label)
                .setMessage(R.string.settings_about_alert_message_label)
                .setNegativeButton(R.string.settings_about_alert_website_button,
                    (dialog, which) -> { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(ABOUT_WEBSITE_URL))); })
                .setPositiveButton(R.string.settings_about_alert_ok_button, null)
                .show();
        });

        // Footer button
        findViewById(R.id.settings_footer_button).setOnClickListener(view -> {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(ABOUT_WEBSITE_URL)));
        });
    }

    @Override
    public void onResume() {
        super.onResume();
        store.addListener(onStoreChange);
        updateSync();
    }

    @Override
    public void onPause() {
        super.onPause();
        store.removeListener(onStoreChange);
    }

    // The sync buttons fit the login, which can change in the login page
    private void updateSync() {
        var loggedIn = api.isLoggedIn();
        findViewById(R.id.settings_login_button).setVisibility(loggedIn ? View.GONE : View.VISIBLE);
        for (var id : new int[] {R.id.settings_server_button, R.id.settings_sync_button, R.id.settings_logout_button})
            findViewById(id).setVisibility(loggedIn ? View.VISIBLE : View.GONE);
        ((TextView)findViewById(R.id.settings_server_label)).setText(Uri.parse(api.getServerUrl()).getHost());
        var syncedAt = store.getSyncedAt();
        ((TextView)findViewById(R.id.settings_synced_label))
            .setText(syncedAt != null ? DateUtils.getRelativeTimeSpanString(
                                            Instant.parse(syncedAt).toEpochMilli(), System.currentTimeMillis(), 0)
                                      : getString(R.string.settings_sync_never));
    }

    // A button that shows the chosen value and asks for another one in a dialog
    private void addChoiceButton(
        int buttonId, int labelId, int titleId, int[] values, int[] nameIds, int value, IntConsumer onChoose) {
        var names = IntStream.of(nameIds).mapToObj(this::getString).toArray(String[] ::new);
        var selected = IntStream.range(0, values.length).filter(i -> values[i] == value).findFirst().orElse(0);
        ((TextView)findViewById(labelId)).setText(names[selected]);
        findViewById(buttonId).setOnClickListener(view -> {
            var alertDialog = new AlertDialog.Builder(this)
                                  .setTitle(titleId)
                                  .setSingleChoiceItems(names, selected,
                                      (dialog, which) -> {
                                          dialog.dismiss();
                                          if (which != selected)
                                              onChoose.accept(values[which]);
                                      })
                                  .show();
            alertDialog.getListView().setPadding(0, 0, 0, dp(this, 16));
        });
    }
}

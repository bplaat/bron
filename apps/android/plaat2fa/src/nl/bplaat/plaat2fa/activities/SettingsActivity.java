/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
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
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.plaat2fa.Importer;
import nl.bplaat.plaat2fa.Native;
import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Settings;
import nl.bplaat.plaat2fa.Sync;
import nl.bplaat.plaat2fa.Vault;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONArray;
import org.json.JSONException;
import org.jspecify.annotations.Nullable;

public class SettingsActivity extends BaseActivity {
    public static final String STORE_PAGE_URL = "https://github.com/bplaat/bron/tree/master/apps/android/plaat2fa";
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";

    private final ActivityResultLauncher<String[]> importLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocument(), uri -> {
            if (uri != null)
                Importer.importFile(this, findViewById(R.id.settings_scroll), uri);
        });
    private final ActivityResultLauncher<String> exportTwofauthLauncher = registerForActivityResult(
        new ActivityResultContracts.CreateDocument("application/json"), uri -> export(uri, true));
    private final ActivityResultLauncher<String> exportOtpauthLauncher =
        registerForActivityResult(new ActivityResultContracts.CreateDocument("text/plain"), uri -> export(uri, false));

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;
    private int versionButtonClickCounter = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_settings);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.settings_scroll));

        // Back button
        findViewById(R.id.settings_back_button).setOnClickListener(view -> finish());

        // Sync
        vault = Vault.get(this);
        findViewById(R.id.settings_connect_button)
            .setOnClickListener(view -> startActivity(new Intent(this, LoginActivity.class)));
        findViewById(R.id.settings_sync_button).setOnClickListener(view -> Sync.run(this, errorMessage -> {
            Snackbar
                .make(
                    view, errorMessage != null ? errorMessage : R.string.settings_synced_message, Snackbar.LENGTH_SHORT)
                .show();
        }));
        findViewById(R.id.settings_disconnect_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.settings_disconnect_button)
                .setMessage(R.string.settings_disconnect_alert_message_label)
                .setPositiveButton(R.string.settings_disconnect_button,
                    (dialog, which) -> {
                        var serverUrl = vault.getServerUrl();
                        if (serverUrl != null) {
                            FetchDataTask.with(this)
                                .load(serverUrl + "/api/auth/logout")
                                .method("POST")
                                .header("Authorization", "Bearer " + vault.getToken())
                                .then(data -> {}, exception -> {})
                                .fetch();
                        }
                        vault.disconnect();
                    })
                .setNegativeButton(R.string.groups_cancel_button, null)
                .show();
        });
        scope.run(this::bindSync);

        // App lock
        Switch appLockSwitch = findViewById(R.id.settings_app_lock_switch);
        appLockSwitch.setChecked(settings.isAppLock());
        findViewById(R.id.settings_app_lock_button).setOnClickListener(view -> {
            if (!appLockSwitch.isChecked() && !canAppLock(this)) {
                Snackbar.make(view, R.string.settings_app_lock_unavailable_message, Snackbar.LENGTH_LONG).show();
                return;
            }
            appLockSwitch.toggle();
            settings.setAppLock(appLockSwitch.isChecked());
        });

        // Backup
        findViewById(R.id.settings_import_button)
            .setOnClickListener(view -> importLauncher.launch(new String[] {"*/*"}));
        findViewById(R.id.settings_export_button).setOnClickListener(view -> chooseExport());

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

    private void bindSync() {
        var connected = computed(() -> {
            vault.version();
            return vault.isConnected();
        });
        visible(findViewById(R.id.settings_connect_button), () -> !connected.get());
        for (var id : new int[] {R.id.settings_server_item, R.id.settings_sync_button, R.id.settings_disconnect_button})
            visible(findViewById(id), connected);
        text(findViewById(R.id.settings_server_label), () -> {
            vault.version();
            var serverUrl = vault.getServerUrl();
            return serverUrl != null ? Uri.parse(serverUrl).getHost() : null;
        });
        text(findViewById(R.id.settings_synced_label), () -> {
            vault.version();
            var syncedAt = vault.getSyncedAt();
            return syncedAt != null ? DateUtils.getRelativeTimeSpanString(
                                          Instant.parse(syncedAt).toEpochMilli(), System.currentTimeMillis(), 0)
                                    : getString(R.string.settings_sync_never);
        });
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
            var density = getResources().getDisplayMetrics().density;
            alertDialog.getListView().setPadding(0, 0, 0, (int)(16 * density));
        });
    }

    // Ask the format of the export and warn that it contains all secrets
    private void chooseExport() {
        new AlertDialog.Builder(this)
            .setTitle(R.string.settings_export_format_title_label)
            .setItems(new String[] {getString(R.string.settings_export_format_twofauth),
                          getString(R.string.settings_export_format_otpauth)},
                (formatDialog, format)
                    -> new AlertDialog.Builder(this)
                        .setTitle(R.string.settings_export_alert_title_label)
                        .setMessage(R.string.settings_export_alert_message_label)
                        .setPositiveButton(R.string.settings_export_alert_export_button,
                            (dialog, which) -> {
                                if (format == 0) {
                                    exportTwofauthLauncher.launch("plaat2fa-export.json");
                                } else {
                                    exportOtpauthLauncher.launch("plaat2fa-export.txt");
                                }
                            })
                        .setNegativeButton(R.string.groups_cancel_button, null)
                        .show())
            .show();
    }

    private void export(@Nullable Uri uri, boolean twofauth) {
        if (uri == null)
            return;
        var view = findViewById(R.id.settings_scroll);
        try (var output = getContentResolver().openOutputStream(uri)) {
            if (output == null)
                throw new IOException("Can't open " + uri);
            var accounts = new JSONArray();
            for (var account : vault.getAccounts())
                accounts.put(account.toJSON());
            var content = twofauth ? Native.exportTwofauth(accounts.toString(), Instant.now().toString())
                                   : Native.exportOtpauth(accounts.toString());
            output.write(content.getBytes(StandardCharsets.UTF_8));
            Snackbar.make(view, R.string.settings_exported_message, Snackbar.LENGTH_SHORT).show();
        } catch (IOException | JSONException | RuntimeException exception) {
            // JSON errors contain the parsed text, which can hold secrets, so they are logged without it
            Log.e(getPackageName(), "Can't export", exception instanceof JSONException ? null : exception);
            Snackbar.make(view, R.string.settings_export_error_message, Snackbar.LENGTH_LONG).show();
        }
    }
}

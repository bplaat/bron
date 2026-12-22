/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.activities;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.time.Instant;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.text.format.DateUtils;
import android.util.Log;
import android.view.View;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.plaat2fa.Importer;
import nl.plaatsoft.plaat2fa.Native;
import nl.plaatsoft.plaat2fa.R;
import nl.plaatsoft.plaat2fa.Sync;
import nl.plaatsoft.plaat2fa.Vault;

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
    private final Runnable onVaultChange = this::updateSync;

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
        vault.addListener(onVaultChange);
        updateSync();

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
        var languages = new String[] {getResources().getString(R.string.settings_language_english),
            getResources().getString(R.string.settings_language_dutch),
            getResources().getString(R.string.settings_language_system)};
        var language = settings.getLanguage();
        ((TextView)findViewById(R.id.settings_language_label)).setText(languages[language]);
        findViewById(R.id.settings_language_button).setOnClickListener(view -> {
            var alertDialog = new AlertDialog.Builder(this)
                                  .setTitle(R.string.settings_language_button)
                                  .setSingleChoiceItems(languages, language,
                                      (dialog, which) -> {
                                          dialog.dismiss();
                                          if (language != which) {
                                              settings.setLanguage(which);
                                              if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU)
                                                  recreate();
                                          }
                                      })
                                  .show();
            var density = getResources().getDisplayMetrics().density;
            alertDialog.getListView().setPadding(0, 0, 0, (int)(16 * density));
        });

        // Themes button
        var themes = new String[] {getResources().getString(R.string.settings_theme_light),
            getResources().getString(R.string.settings_theme_dark),
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q
                ? getResources().getString(R.string.settings_theme_battery_saver)
                : getResources().getString(R.string.settings_theme_system)};
        var theme = settings.getTheme();
        ((TextView)findViewById(R.id.settings_theme_label)).setText(themes[theme]);
        findViewById(R.id.settings_theme_button).setOnClickListener(view -> {
            var alertDialog = new AlertDialog.Builder(this)
                                  .setTitle(R.string.settings_theme_button)
                                  .setSingleChoiceItems(themes, theme,
                                      (dialog, which) -> {
                                          dialog.dismiss();
                                          if (theme != which) {
                                              settings.setTheme(which);
                                              recreate();
                                          }
                                      })
                                  .show();
            var density = getResources().getDisplayMetrics().density;
            alertDialog.getListView().setPadding(0, 0, 0, (int)(16 * density));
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
    public void onDestroy() {
        super.onDestroy();
        vault.removeListener(onVaultChange);
    }

    private void updateSync() {
        var connected = vault.isConnected();
        findViewById(R.id.settings_connect_button).setVisibility(connected ? View.GONE : View.VISIBLE);
        for (var id : new int[] {R.id.settings_server_item, R.id.settings_sync_button, R.id.settings_disconnect_button})
            findViewById(id).setVisibility(connected ? View.VISIBLE : View.GONE);
        var serverUrl = vault.getServerUrl();
        ((TextView)findViewById(R.id.settings_server_label))
            .setText(serverUrl != null ? Uri.parse(serverUrl).getHost() : null);
        var syncedAt = vault.getSyncedAt();
        ((TextView)findViewById(R.id.settings_synced_label))
            .setText(syncedAt != null ? DateUtils.getRelativeTimeSpanString(
                                            Instant.parse(syncedAt).toEpochMilli(), System.currentTimeMillis(), 0)
                                      : getString(R.string.settings_sync_never));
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
            Log.e(getPackageName(), "Can't export", exception);
            Snackbar.make(view, R.string.settings_export_error_message, Snackbar.LENGTH_LONG).show();
        }
    }
}

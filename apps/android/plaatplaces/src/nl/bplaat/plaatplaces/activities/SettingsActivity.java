/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatplaces.activities;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.plaatplaces.Places;
import nl.bplaat.plaatplaces.R;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONException;
import org.jspecify.annotations.Nullable;

@SuppressWarnings("this-escape")
public class SettingsActivity extends BaseActivity {
    public static final String STORE_PAGE_URL = "https://github.com/bplaat/bron/tree/master/apps/android/plaatplaces";
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";

    private final ActivityResultLauncher<String> exportLauncher =
        registerForActivityResult(new ActivityResultContracts.CreateDocument("application/json"), this::exportBackup);
    private final ActivityResultLauncher<String[]> importLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocument(), this::importBackup);
    private final Runnable onPlacesChange = this::updateProfile;

    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private int versionButtonClickCounter = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_settings);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.settings_scroll));
        places = Places.get(this);

        // Back button
        findViewById(R.id.settings_back_button).setOnClickListener(view -> finish());

        // Profiles
        findViewById(R.id.settings_profile_button).setOnClickListener(view -> showProfileDialog());
        findViewById(R.id.settings_add_profile_button)
            .setOnClickListener(view -> showNameDialog(R.string.settings_add_profile_button, "", name -> {
                places.setProfile(places.addProfile(name));
            }));
        findViewById(R.id.settings_rename_profile_button)
            .setOnClickListener(view
                -> showNameDialog(R.string.settings_rename_profile_button, places.getProfile().name(),
                    name -> places.renameProfile(places.getProfileId(), name)));
        findViewById(R.id.settings_delete_profile_button).setOnClickListener(view -> {
            if (places.getProfiles().size() == 1) {
                Snackbar.make(view, R.string.settings_delete_last_profile_message, Snackbar.LENGTH_SHORT).show();
                return;
            }
            new AlertDialog.Builder(this)
                .setTitle(getString(R.string.settings_delete_profile_alert_title, places.getProfile().name()))
                .setMessage(R.string.settings_delete_profile_alert_message)
                .setPositiveButton(R.string.settings_delete_profile_button,
                    (dialog, which) -> places.deleteProfile(places.getProfileId()))
                .setNegativeButton(R.string.settings_cancel_button, null)
                .show();
        });
        places.addListener(onPlacesChange);
        updateProfile();

        // Backup
        findViewById(R.id.settings_export_button)
            .setOnClickListener(view -> exportLauncher.launch("plaatplaces-backup.json"));
        findViewById(R.id.settings_import_button)
            .setOnClickListener(view -> importLauncher.launch(new String[] {"application/json", "*/*"}));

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
    protected void onDestroy() {
        super.onDestroy();
        places.removeListener(onPlacesChange);
    }

    private void updateProfile() {
        ((TextView)findViewById(R.id.settings_profile_label)).setText(places.getProfile().name());
    }

    private void showNameDialog(int title, String name, Consumer<String> callback) {
        var input = new EditText(this);
        input.setText(name);
        input.setSingleLine();
        input.setSelectAllOnFocus(true);
        var container = new FrameLayout(this);
        var padding = (int)(24 * getResources().getDisplayMetrics().density);
        container.setPadding(padding, padding / 2, padding, 0);
        container.addView(input);
        new AlertDialog.Builder(this)
            .setTitle(title)
            .setView(container)
            .setPositiveButton(R.string.settings_save_button,
                (dialog, which) -> {
                    var newName = input.getText().toString().trim();
                    if (!newName.isEmpty())
                        callback.accept(newName);
                })
            .setNegativeButton(R.string.settings_cancel_button, null)
            .show();
        input.requestFocus();
    }

    private void exportBackup(@Nullable Uri uri) {
        if (uri == null)
            return;
        var scroll = findViewById(R.id.settings_scroll);
        try (var outputStream = getContentResolver().openOutputStream(uri)) {
            if (outputStream == null)
                throw new IOException("Can't open the file");
            outputStream.write(places.exportBackup().toString(2).getBytes(StandardCharsets.UTF_8));
            Snackbar.make(scroll, R.string.settings_exported_message, Snackbar.LENGTH_SHORT).show();
        } catch (IOException | JSONException exception) {
            Snackbar.make(scroll, R.string.settings_export_error_message, Snackbar.LENGTH_SHORT).show();
        }
    }

    private void importBackup(@Nullable Uri uri) {
        if (uri == null)
            return;
        var scroll = findViewById(R.id.settings_scroll);
        try (var inputStream = getContentResolver().openInputStream(uri)) {
            if (inputStream == null)
                throw new IOException("Can't open the file");
            var profiles = Places.readBackup(new String(inputStream.readAllBytes(), StandardCharsets.UTF_8));
            new AlertDialog.Builder(this)
                .setTitle(getResources().getQuantityString(
                    R.plurals.settings_import_alert_title, profiles.size(), profiles.size()))
                .setMessage(R.string.settings_import_alert_message)
                .setPositiveButton(R.string.settings_import_button,
                    (dialog, which) -> {
                        places.importBackup(profiles);
                        Snackbar.make(scroll, R.string.settings_imported_message, Snackbar.LENGTH_SHORT).show();
                    })
                .setNegativeButton(R.string.settings_cancel_button, null)
                .show();
        } catch (IOException | JSONException exception) {
            Snackbar.make(scroll, R.string.settings_import_error_message, Snackbar.LENGTH_SHORT).show();
        }
    }
}

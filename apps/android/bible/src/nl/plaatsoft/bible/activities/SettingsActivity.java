/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.Arrays;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.widget.CompoundButton;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.Settings;
import nl.plaatsoft.bible.services.DailyVerseService;

import org.jspecify.annotations.Nullable;

public class SettingsActivity extends BaseActivity {
    public static final String STORE_PAGE_URL = "https://github.com/bplaat/bron/tree/master/apps/android/bible";
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";

    private final Signal<Integer> font = signal(0);
    private final Signal<Boolean> dailyNotification = signal(false);
    private final ActivityResultLauncher<String> notificationPermissionLauncher =
        registerForActivityResult(new ActivityResultContracts.RequestPermission(), granted -> {
            if (granted)
                dailyNotification.set(true);
        });

    private int versionButtonClickCounter = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_settings);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.settings_scroll));

        // Back button
        findViewById(R.id.settings_back_button).setOnClickListener(view -> finish());

        // Font button
        var fonts = new String[] {
            getResources().getString(R.string.settings_font_serif),
            getResources().getString(R.string.settings_font_sans_serif),
            getResources().getString(R.string.settings_font_monospace),
        };
        font.set(settings.getFont());
        text(findViewById(R.id.settings_font_label), () -> fonts[font.get()]);
        findViewById(R.id.settings_font_button).setOnClickListener(view -> {
            var alertDialog = new AlertDialog.Builder(this)
                                  .setTitle(R.string.settings_font_button)
                                  .setSingleChoiceItems(fonts, font.get(),
                                      (dialog, which) -> {
                                          dialog.dismiss();
                                          settings.setFont(which);
                                          font.set(which);
                                      })
                                  .show();
            var density = getResources().getDisplayMetrics().density;
            alertDialog.getListView().setPadding(0, 0, 0, (int)(16 * density));
        });

        // Language button
        var languages = Arrays.asList(
            Settings.LANGUAGE_ENGLISH, Settings.LANGUAGE_DUTCH, Settings.LANGUAGE_GERMAN, Settings.LANGUAGE_SYSTEM);
        var labels = new String[] {getResources().getString(R.string.settings_language_english),
            getResources().getString(R.string.settings_language_dutch),
            getResources().getString(R.string.settings_language_german),
            getResources().getString(R.string.settings_language_system)};
        var language = settings.getLanguage();
        ((TextView)findViewById(R.id.settings_language_label)).setText(labels[languages.indexOf(language)]);
        findViewById(R.id.settings_language_button).setOnClickListener(view -> {
            var alertDialog = new AlertDialog.Builder(this)
                                  .setTitle(R.string.settings_language_button)
                                  .setSingleChoiceItems(labels, languages.indexOf(language),
                                      (dialog, which) -> {
                                          dialog.dismiss();
                                          if (language != languages.get(which)) {
                                              settings.setLanguage(languages.get(which));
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

        // Daily notification switch
        var dailyNotificationSwitch = (Switch)findViewById(R.id.settings_daily_notification_switch);
        dailyNotification.set(settings.isDailyNotification());
        bind(dailyNotificationSwitch, Switch::setChecked, dailyNotification);
        dailyNotificationSwitch.setOnCheckedChangeListener((CompoundButton buttonView, boolean isChecked) -> {
            dailyNotification.set(isChecked);
            if (isChecked && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                if (checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED) {
                    dailyNotification.set(false);
                    notificationPermissionLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS);
                    return;
                }
            }
            settings.setDailyNotification(isChecked);
            if (isChecked) {
                DailyVerseService.schedule(this);
            } else {
                DailyVerseService.cancel(this);
            }
        });
        ((LinearLayout)findViewById(R.id.settings_daily_notification_button))
            .setOnClickListener(v -> dailyNotificationSwitch.toggle());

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
}

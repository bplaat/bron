/*
 * Copyright (c) 2021-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.Objects;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.text.format.DateUtils;
import android.text.format.Formatter;
import android.util.Log;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.components.RescanDialog;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.services.Downloads;
import nl.plaatsoft.bassiemusic.services.LibraryService;

import org.jspecify.annotations.Nullable;

public class SettingsActivity extends BaseActivity {
    public static final String STORE_PAGE_URL =
        "https://play.google.com/store/apps/details?id=nl.plaatsoft.bassiemusic";
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";

    private final ActivityResultLauncher<Uri> folderLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocumentTree(), folder -> {
            if (folder != null)
                setFolder(folder);
        });
    private final Runnable serverListener = this::updateServerSettings;
    private final Consumer<Library> libraryListener = this::onLibraryChanged;
    private @SuppressWarnings({"null", "NullAway.Init"}) LibraryService libraryService;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView serverLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView syncLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView downloadsLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) ProgressBar downloadsProgress;
    private @SuppressWarnings({"null", "NullAway.Init"}) Switch offlineAllSwitch;
    private @SuppressWarnings({"null", "NullAway.Init"}) Switch offlineWifiSwitch;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView folderLabel;
    private int versionButtonClickCounter = 0;
    private @Nullable AlertDialog rescanDialog;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_settings);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.settings_scroll));

        // Back button
        ((ImageButton)findViewById(R.id.settings_back_button)).setOnClickListener(v -> { finish(); });

        // Remember music button
        var rememberMusicSwitch = (Switch)findViewById(R.id.settings_remember_music_switch);
        rememberMusicSwitch.setChecked(settings.isRememberMusic());
        rememberMusicSwitch.setOnCheckedChangeListener(
            (CompoundButton buttonView, boolean isChecked) -> settings.setRememberMusic(isChecked));

        ((LinearLayout)findViewById(R.id.settings_remember_music_button)).setOnClickListener(v -> {
            rememberMusicSwitch.toggle();
        });

        // Rescan button
        findViewById(R.id.settings_rescan_button).setOnClickListener(view -> rescanDialog = RescanDialog.show(this));

        // Artist photos button
        updateArtistPhotosLabel();
        findViewById(R.id.settings_artist_photos_button).setOnClickListener(view -> showArtistPhotosDialog());

        showServerSettings();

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

        // Fast scroll button
        var fastScrollSwitch = (Switch)findViewById(R.id.settings_fast_scroll_switch);
        fastScrollSwitch.setChecked(settings.isFastScroll());
        fastScrollSwitch.setOnCheckedChangeListener(
            (CompoundButton buttonView, boolean isChecked) -> { settings.setFastScroll(isChecked); });

        ((LinearLayout)findViewById(R.id.settings_fast_scroll_button)).setOnClickListener(v -> {
            fastScrollSwitch.toggle();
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

    // MARK: Server
    private void updateArtistPhotosLabel() {
        ((TextView)findViewById(R.id.settings_artist_photos_label))
            .setText(settings.getSpotifyClientId() != null ? R.string.settings_artist_photos_on
                                                           : R.string.settings_artist_photos_off);
    }

    // The credentials of a Spotify app of the user, the artists on the device get their photo from Spotify
    private void showArtistPhotosDialog() {
        var view = LayoutInflater.from(this).inflate(R.layout.dialog_spotify, null);
        var clientIdInput = (EditText)view.findViewById(R.id.spotify_client_id_input);
        var clientSecretInput = (EditText)view.findViewById(R.id.spotify_client_secret_input);
        clientIdInput.setText(settings.getSpotifyClientId());
        clientSecretInput.setText(settings.getSpotifyClientSecret());
        var builder = new AlertDialog.Builder(this)
                          .setTitle(R.string.spotify_title_label)
                          .setView(view)
                          .setNegativeButton(R.string.dialog_cancel_button, null)
                          .setPositiveButton(R.string.dialog_save_button, (dialog, which) -> {
                              var clientId = clientIdInput.getText().toString().trim();
                              var clientSecret = clientSecretInput.getText().toString().trim();
                              if (clientId.isEmpty() || clientSecret.isEmpty())
                                  return;
                              settings.setSpotify(clientId, clientSecret);
                              updateArtistPhotosLabel();
                              libraryService.lookUpArtistPhotos();
                          });
        if (settings.getSpotifyClientId() != null)
            builder.setNeutralButton(R.string.spotify_off_button, (dialog, which) -> {
                settings.setSpotify(null, null);
                updateArtistPhotosLabel();
            });
        builder.show();
    }

    private void showServerSettings() {
        serverLabel = findViewById(R.id.settings_server_label);
        syncLabel = findViewById(R.id.settings_sync_label);
        downloadsLabel = findViewById(R.id.settings_downloads_label);
        downloadsProgress = findViewById(R.id.settings_downloads_progress);
        offlineAllSwitch = findViewById(R.id.settings_offline_all_switch);
        offlineWifiSwitch = findViewById(R.id.settings_offline_wifi_switch);
        folderLabel = findViewById(R.id.settings_offline_folder_label);

        findViewById(R.id.settings_login_button)
            .setOnClickListener(v -> startActivity(new Intent(this, LoginActivity.class)));
        findViewById(R.id.settings_sync_button).setOnClickListener(v -> libraryService.sync().run());
        findViewById(R.id.settings_logout_button).setOnClickListener(v -> showLogoutDialog());

        findViewById(R.id.settings_downloads_button).setOnClickListener(v -> libraryService.sync().run());
        findViewById(R.id.settings_offline_all_button).setOnClickListener(v -> {
            var library = libraryService.getLibrary();
            if (library != null)
                setPinned(library.toQueue(), !library.isPinned(Queue.TRACKS_ID));
        });
        findViewById(R.id.settings_offline_wifi_button).setOnClickListener(v -> {
            settings.setDownloadWifiOnly(!settings.isDownloadWifiOnly());
            updateServerSettings();
            libraryService.updateDownloads();
        });
        findViewById(R.id.settings_offline_folder_button).setOnClickListener(v -> showFolderDialog());

        libraryService = LibraryService.getInstance(this);
        libraryService.addListener(libraryListener);
        libraryService.sync().addListener(serverListener);
        libraryService.downloads().addListener(serverListener);
        updateServerSettings();
    }

    private void onLibraryChanged(Library library) {
        updateServerSettings();
    }

    private void updateServerSettings() {
        var login = Session.getInstance(this).getLogin();
        var loginVisibility = login != null ? View.VISIBLE : View.GONE;
        findViewById(R.id.settings_login_button)
            .setVisibility(login == null || login.isExpired() ? View.VISIBLE : View.GONE);
        findViewById(R.id.settings_server_button).setVisibility(loginVisibility);
        findViewById(R.id.settings_sync_button).setVisibility(loginVisibility);
        findViewById(R.id.settings_logout_button).setVisibility(loginVisibility);
        findViewById(R.id.settings_offline_section).setVisibility(loginVisibility);
        if (login == null)
            return;

        serverLabel.setText(Uri.parse(login.serverUrl()).getHost());
        syncLabel.setText(getSyncText(login));

        var downloads = libraryService.downloads();
        downloadsLabel.setText(getDownloadsText(downloads));
        downloadsProgress.setVisibility(downloads.isRunning() ? View.VISIBLE : View.GONE);
        downloadsProgress.setProgress((int)(downloads.getProgress() * downloadsProgress.getMax()));
        var library = libraryService.getLibrary();
        offlineAllSwitch.setChecked(library != null && library.isPinned(Queue.TRACKS_ID));
        offlineWifiSwitch.setChecked(settings.isDownloadWifiOnly());
        var folder = settings.getDownloadFolder();
        folderLabel.setText(folder != null
                ? Objects.requireNonNull(DocumentsContract.getTreeDocumentId(folder)).replaceFirst("^primary:", "")
                : getString(R.string.settings_offline_folder_default));
    }

    private CharSequence getSyncText(Session.Login login) {
        if (login.isExpired())
            return getString(R.string.sync_expired_message);
        if (libraryService.sync().isRunning())
            return getString(R.string.settings_sync_running);
        if (libraryService.sync().getErrorId() != 0)
            return getString(libraryService.sync().getErrorId());
        return settings.getSyncedAt() != 0 ? DateUtils.getRelativeTimeSpanString(settings.getSyncedAt())
                                           : getString(R.string.settings_sync_never);
    }

    private String getDownloadsText(Downloads downloads) {
        if (downloads.isRunning())
            return getString(R.string.downloads_progress_label,
                downloads.getTotalCount() - downloads.getRemainingCount(), downloads.getTotalCount());
        if (downloads.getErrorId() != 0)
            return getString(downloads.getErrorId());
        if (downloads.getRemainingCount() > 0)
            return getString(R.string.downloads_waiting_label, downloads.getRemainingCount());
        return getString(R.string.downloads_files_label,
            getResources().getQuantityString(
                R.plurals.tracks_label, downloads.getFileCount(), downloads.getFileCount()),
            Formatter.formatShortFileSize(this, downloads.getFileSize()));
    }

    private void showLogoutDialog() {
        var message = getString(R.string.settings_logout_message);
        if (libraryService.hasUnsyncedChanges())
            message += "\n\n" + getString(R.string.settings_logout_unsynced_message);
        new AlertDialog.Builder(this)
            .setTitle(R.string.settings_logout_button)
            .setMessage(message)
            .setNegativeButton(R.string.dialog_cancel_button, null)
            .setPositiveButton(R.string.settings_logout_button, (dialog, which) -> libraryService.logout())
            .show();
    }

    private void showFolderDialog() {
        var items = new String[] {
            getString(R.string.settings_offline_folder_default), getString(R.string.settings_offline_folder_choose)};
        new AlertDialog.Builder(this)
            .setTitle(R.string.settings_offline_folder_button)
            .setItems(items,
                (dialog, which) -> {
                    if (which == 0)
                        setFolder(null);
                    else
                        folderLauncher.launch(null);
                })
            .setNegativeButton(R.string.dialog_cancel_button, null)
            .show();
    }

    // Only for new downloads, the files that are already there stay where they are and keep their permission
    private void setFolder(@Nullable Uri folder) {
        if (folder != null) {
            getContentResolver().takePersistableUriPermission(
                folder, Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        }
        settings.setDownloadFolder(folder);
        updateServerSettings();
        libraryService.updateDownloads();
    }

    @Override
    public void onDestroy() {
        libraryService.removeListener(libraryListener);
        libraryService.sync().removeListener(serverListener);
        libraryService.downloads().removeListener(serverListener);
        if (rescanDialog != null)
            rescanDialog.dismiss();
        super.onDestroy();
    }
}

/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.alerts;

import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.util.Log;
import android.view.View;
import androidx.activity.ComponentActivity;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.IntentSenderRequest;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.lifecycle.DefaultLifecycleObserver;
import androidx.lifecycle.LifecycleOwner;

import com.google.android.play.core.appupdate.AppUpdateInfo;
import com.google.android.play.core.appupdate.AppUpdateManager;
import com.google.android.play.core.appupdate.AppUpdateManagerFactory;
import com.google.android.play.core.appupdate.AppUpdateOptions;
import com.google.android.play.core.install.InstallStateUpdatedListener;
import com.google.android.play.core.install.model.AppUpdateType;
import com.google.android.play.core.install.model.InstallStatus;
import com.google.android.play.core.install.model.UpdateAvailability;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

public class UpdateAlert {
    private static final Pattern VERSION_PATTERN = Pattern.compile("(\\d+)\\.(\\d+)\\.(\\d+)");

    /// Update the app in the app when Google Play installed it, else show an update alert
    public static void checkAndShow(ComponentActivity activity, String versionUrl, String updatePageUrl) {
        checkAndShow(activity, null, versionUrl, updatePageUrl);
    }

    /// Update the app in the app when Google Play installed it, with a restart snackbar above snackbarAnchor. Else
    /// show an update alert when the version at versionUrl is newer, the version is filled in at %s in updatePageUrl.
    public static void checkAndShow(
        ComponentActivity activity, @Nullable View snackbarAnchor, String versionUrl, String updatePageUrl) {
        if (GooglePlay.isInstaller(activity))
            new PlayUpdate(activity, snackbarAnchor).check();
        else
            showWhenNewer(activity, versionUrl, updatePageUrl);
    }

    private static void showWhenNewer(ComponentActivity activity, String versionUrl, String updatePageUrl) {
        FetchDataTask.with(activity)
            .load(versionUrl)
            .then(data -> {
                // A dialog can't be shown when the activity is closed by now
                if (activity.isFinishing() || activity.isDestroyed())
                    return;
                try {
                    var matcher = VERSION_PATTERN.matcher(new String(data, StandardCharsets.UTF_8));
                    if (matcher.find()) {
                        var foundVersion = matcher.group();
                        var appName = activity.getPackageManager().getApplicationLabel(activity.getApplicationInfo());
                        var appVersion =
                            activity.getPackageManager().getPackageInfo(activity.getPackageName(), 0).versionName;
                        if (isNewerVersion(foundVersion, appVersion)) {
                            new AlertDialog.Builder(activity)
                                .setTitle(activity.getString(R.string.updatealert_title_label, appName))
                                .setMessage(activity.getString(
                                    R.string.updatealert_message_label, foundVersion, appName, appVersion))
                                .setPositiveButton(R.string.updatealert_update_button,
                                    (dialog, which) -> {
                                        activity.startActivity(new Intent(
                                            Intent.ACTION_VIEW, Uri.parse(String.format(updatePageUrl, foundVersion))));
                                    })
                                .setNegativeButton(R.string.updatealert_later_button, null)
                                .show();
                        }
                    }
                } catch (NameNotFoundException exception) {
                    Log.e(activity.getPackageName(), "Can't get app version", exception);
                }
            })
            .fetch();
    }

    /// Whether a major.minor.patch version is newer than the version of the app
    private static boolean isNewerVersion(String version, @Nullable String appVersion) {
        if (appVersion == null)
            return true;
        var matcher = VERSION_PATTERN.matcher(version);
        var appMatcher = VERSION_PATTERN.matcher(appVersion);
        if (!matcher.find() || !appMatcher.find())
            return !version.equals(appVersion);
        for (var group = 1; group <= 3; group++) {
            var part = Integer.parseInt(matcher.group(group));
            var appPart = Integer.parseInt(appMatcher.group(group));
            if (part != appPart)
                return part > appPart;
        }
        return false;
    }

    // An in-app update from Google Play, which lives as long as the activity
    private static class PlayUpdate implements DefaultLifecycleObserver {
        // A Google Play release with this update priority or higher must be installed before the app can be used
        private static final int IMMEDIATE_PRIORITY = 4;

        private final ComponentActivity activity;
        private final @Nullable View snackbarAnchor;
        private final AppUpdateManager manager;
        private final ActivityResultLauncher<IntentSenderRequest> updateLauncher;
        private final InstallStateUpdatedListener installListener = state -> {
            if (state.installStatus() == InstallStatus.DOWNLOADED)
                showRestart();
        };
        private boolean isUpdating;
        private boolean isImmediate;

        PlayUpdate(ComponentActivity activity, @Nullable View snackbarAnchor) {
            this.activity = activity;
            this.snackbarAnchor = snackbarAnchor;
            manager = AppUpdateManagerFactory.create(activity);
            manager.registerListener(installListener);
            // Not bound to the lifecycle, so the check can also start after the activity is started
            updateLauncher = activity.getActivityResultRegistry().register(
                "UpdateAlert", new ActivityResultContracts.StartIntentSenderForResult(), result -> {
                    isUpdating = false;
                    if (isImmediate && result.getResultCode() != ComponentActivity.RESULT_OK)
                        activity.finish();
                });
            activity.getLifecycle().addObserver(this);
        }

        void check() {
            manager.getAppUpdateInfo().addOnSuccessListener(info -> {
                if (info.updateAvailability() != UpdateAvailability.UPDATE_AVAILABLE)
                    return;
                if (info.updatePriority() >= IMMEDIATE_PRIORITY && info.isUpdateTypeAllowed(AppUpdateType.IMMEDIATE))
                    start(info, AppUpdateType.IMMEDIATE);
                else if (info.isUpdateTypeAllowed(AppUpdateType.FLEXIBLE))
                    start(info, AppUpdateType.FLEXIBLE);
            });
        }

        // A downloaded update still needs a restart and an immediate update must be finished
        @Override
        public void onResume(LifecycleOwner owner) {
            manager.getAppUpdateInfo().addOnSuccessListener(info -> {
                if (info.installStatus() == InstallStatus.DOWNLOADED)
                    showRestart();
                else if (info.updateAvailability() == UpdateAvailability.DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS
                    && info.updatePriority() >= IMMEDIATE_PRIORITY)
                    start(info, AppUpdateType.IMMEDIATE);
            });
        }

        @Override
        public void onDestroy(LifecycleOwner owner) {
            manager.unregisterListener(installListener);
            updateLauncher.unregister();
        }

        private void start(AppUpdateInfo info, int type) {
            if (isUpdating)
                return;
            isUpdating = true;
            isImmediate = type == AppUpdateType.IMMEDIATE;
            manager.startUpdateFlowForResult(info, updateLauncher, AppUpdateOptions.newBuilder(type).build());
        }

        private void showRestart() {
            if (activity.isDestroyed())
                return;
            var appName = activity.getPackageManager().getApplicationLabel(activity.getApplicationInfo());
            Snackbar
                .make(snackbarAnchor != null ? snackbarAnchor : activity.findViewById(android.R.id.content),
                    activity.getString(R.string.updatealert_downloaded_message, appName), Snackbar.LENGTH_LONG)
                .setAction(R.string.updatealert_restart_button, view -> manager.completeUpdate())
                .setAnchorView(snackbarAnchor)
                .show();
        }
    }
}

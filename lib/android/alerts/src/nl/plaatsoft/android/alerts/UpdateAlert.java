/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.alerts;

import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchDataTask;

import org.jspecify.annotations.Nullable;

public class UpdateAlert {
    private static final String PLAY_STORE_PACKAGE = "com.android.vending";
    private static final Pattern VERSION_PATTERN = Pattern.compile("(\\d+)\\.(\\d+)\\.(\\d+)");

    /// Show an update alert when the version at versionUrl is newer, the version is filled in at %s in updatePageUrl
    @SuppressWarnings("unused")
    public static void checkAndShow(Context context, String versionUrl, String updatePageUrl) {
        // Google Play updates the apps that it installed itself, and signs them with another key than the APKs of
        // the update page, so only an APK that is installed directly can be updated with them
        if (PLAY_STORE_PACKAGE.equals(getInstallerPackageName(context))) {
            return;
        }

        // Fetch version url
        FetchDataTask.with(context)
            .load(versionUrl)
            .then(data -> {
                // A dialog can't be shown when the activity is closed by now
                if (context instanceof Activity activity && (activity.isFinishing() || activity.isDestroyed()))
                    return;
                try {
                    var matcher = VERSION_PATTERN.matcher(new String(data, StandardCharsets.UTF_8));
                    if (matcher.find()) {
                        var foundVersion = matcher.group();
                        var appName = context.getPackageManager().getApplicationLabel(context.getApplicationInfo());
                        var appVersion =
                            context.getPackageManager().getPackageInfo(context.getPackageName(), 0).versionName;
                        if (isNewerVersion(foundVersion, appVersion)) {
                            new AlertDialog.Builder(context)
                                .setTitle(context.getString(R.string.updatealert_title_label, appName))
                                .setMessage(context.getString(
                                    R.string.updatealert_message_label, foundVersion, appName, appVersion))
                                .setPositiveButton(R.string.updatealert_update_button,
                                    (dialog, which) -> {
                                        context.startActivity(new Intent(
                                            Intent.ACTION_VIEW, Uri.parse(String.format(updatePageUrl, foundVersion))));
                                    })
                                .setNegativeButton(R.string.updatealert_later_button, null)
                                .show();
                        }
                    }
                } catch (NameNotFoundException exception) {
                    Log.e(context.getPackageName(), "Can't get app version", exception);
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

    @SuppressWarnings("deprecation")
    private static @Nullable String getInstallerPackageName(Context context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                return context.getPackageManager()
                    .getInstallSourceInfo(context.getPackageName())
                    .getInstallingPackageName();
            } catch (PackageManager.NameNotFoundException e) {
                return null;
            }
        }
        return context.getPackageManager().getInstallerPackageName(context.getPackageName());
    }
}

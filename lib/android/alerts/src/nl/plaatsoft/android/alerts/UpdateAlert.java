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

    /// Show an update alert when the version at versionUrl differs, the version is filled in at %s in updatePageUrl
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
                    var matcher =
                        Pattern.compile("(\\d+\\.\\d+\\.\\d+)").matcher(new String(data, StandardCharsets.UTF_8));
                    if (matcher.find()) {
                        var foundVersion = matcher.group(1);
                        var appName = context.getPackageManager().getApplicationLabel(context.getApplicationInfo());
                        var appVersion =
                            context.getPackageManager().getPackageInfo(context.getPackageName(), 0).versionName;
                        if (!foundVersion.equals(appVersion)) {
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

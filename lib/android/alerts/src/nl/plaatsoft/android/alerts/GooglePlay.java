/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.alerts;

import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;

// Google Play signs the apps that it installed with another key than the APKs of the GitHub releases, so an app
// installed by Google Play is updated and rated there, and else on GitHub
final class GooglePlay {
    private static final String PLAY_STORE_PACKAGE = "com.android.vending";

    private GooglePlay() {}

    @SuppressWarnings("deprecation")
    static boolean isInstaller(Context context) {
        try {
            var installer = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
                ? context.getPackageManager().getInstallSourceInfo(context.getPackageName()).getInstallingPackageName()
                : context.getPackageManager().getInstallerPackageName(context.getPackageName());
            return PLAY_STORE_PACKAGE.equals(installer);
        } catch (PackageManager.NameNotFoundException exception) {
            return false;
        }
    }

    static String storePageUrl(Context context) {
        return "https://play.google.com/store/apps/details?id=" + context.getPackageName();
    }
}

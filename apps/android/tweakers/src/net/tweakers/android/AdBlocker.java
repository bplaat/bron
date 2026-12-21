/*
 * Copyright (c) 2020-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package net.tweakers.android;

import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.Objects;
import java.util.Set;

import android.content.Context;
import android.net.Uri;
import android.util.Log;
import android.webkit.WebResourceResponse;

import org.jspecify.annotations.Nullable;

public class AdBlocker {
    private static @Nullable AdBlocker instance;

    private final Set<String> hostsBlacklist = new HashSet<>();

    // The hosts of https://github.com/anudeepND/blacklist, without subdomains of other listed hosts
    private AdBlocker(Context context) {
        try (var bufferedReader = new BufferedReader(
                 new InputStreamReader(context.getAssets().open("blacklist-adservers.txt"), StandardCharsets.UTF_8))) {
            String line;
            while ((line = bufferedReader.readLine()) != null) {
                if (line.length() > 0) {
                    hostsBlacklist.add(line);
                }
            }
        } catch (Exception exception) {
            Log.e(context.getPackageName(), "Can't read / parse adservers hosts file", exception);
        }
    }

    public static AdBlocker getInstance(Context context) {
        if (instance == null) {
            instance = new AdBlocker(context);
        }
        return Objects.requireNonNull(instance);
    }

    public boolean isAd(Uri uri) {
        return isAdHost(uri.getHost());
    }

    private boolean isAdHost(@Nullable String host) {
        if (host == null || host.length() == 0) {
            return false;
        }

        var index = host.indexOf(".");
        return index >= 0
            && (hostsBlacklist.contains(host) || (index + 1 < host.length() && isAdHost(host.substring(index + 1))));
    }

    public WebResourceResponse createEmptyResource() {
        return new WebResourceResponse("text/plain", "utf-8", new ByteArrayInputStream(new byte[0]));
    }
}

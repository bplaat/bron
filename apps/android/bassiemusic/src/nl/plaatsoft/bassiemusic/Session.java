/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic;

import java.util.Map;

import android.content.Context;
import android.content.SharedPreferences;
import android.net.Uri;

import org.jspecify.annotations.Nullable;

public final class Session {
    /** An expired login has to log in again, but its music stays until the user logs out */
    public record Login(String serverUrl, String userId, String token, boolean isExpired) {}

    private static @Nullable Session instance;

    private final SharedPreferences prefs;
    private volatile @Nullable Login login;

    private Session(Context context) {
        prefs = context.getSharedPreferences("session", Context.MODE_PRIVATE);
        var serverUrl = prefs.getString("server_url", null);
        var userId = prefs.getString("user_id", null);
        var token = prefs.getString("token", null);
        if (serverUrl != null && userId != null && token != null)
            login = new Login(serverUrl, userId, token, prefs.getBoolean("is_expired", false));
    }

    public static synchronized Session getInstance(Context context) {
        if (instance == null)
            instance = new Session(context.getApplicationContext());
        return instance;
    }

    public @Nullable Login getLogin() {
        return login;
    }

    public void setLogin(@Nullable Login login) {
        this.login = login;
        if (login != null)
            prefs.edit()
                .putString("server_url", login.serverUrl())
                .putString("user_id", login.userId())
                .putString("token", login.token())
                .putBoolean("is_expired", login.isExpired())
                .apply();
        else
            prefs.edit().clear().apply();
    }

    /** The headers to load something with, the token is only sent to the server that it is from */
    public Map<String, String> getHeaders(Uri uri) {
        var login = this.login;
        if (login == null)
            return Map.of();
        var serverUri = Uri.parse(login.serverUrl());
        var isServer = serverUri.getScheme() != null && serverUri.getScheme().equals(uri.getScheme())
            && serverUri.getHost() != null && serverUri.getHost().equals(uri.getHost())
            && serverUri.getPort() == uri.getPort();
        return isServer ? Map.of("Authorization", "Bearer " + login.token()) : Map.of();
    }
}

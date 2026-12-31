/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.nio.charset.StandardCharsets;

import android.content.Context;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

// The optional session with the PlaatNotes server and the requests to its API
public class Api {
    private static @Nullable Api instance;

    private final Context context;
    private final Settings settings;

    private Api(Context context) {
        this.context = context;
        settings = new Settings(context);
    }

    public static Api get(Context context) {
        if (instance == null)
            instance = new Api(context.getApplicationContext());
        return instance;
    }

    public boolean isLoggedIn() {
        return settings.getToken() != null;
    }

    public String getServerUrl() {
        return settings.getServerUrl();
    }

    public String getUserId() {
        var userId = settings.getUserId();
        return userId != null ? userId : "";
    }

    // Log in to sync the notes, the first sync sends all notes
    public void login(String serverUrl, String token, String userId) {
        settings.setServerUrl(serverUrl);
        settings.setSession(token, userId);
        Store.get(context).connect(serverUrl, userId);
        Sync.run(context, null);
        Push.register(context);
    }

    // Remove this device and the session from the server, the app forgets them even when the server can't be reached.
    // The notes stay on this device and on the server
    public void logout() {
        var deviceId = settings.getDeviceId();
        if (deviceId != null)
            request("DELETE", "devices/" + deviceId, null).then(data -> {}, exception -> {}).fetch();
        request("POST", "auth/logout", null).then(data -> {}, exception -> {}).fetch();
        Push.unregister();
        clearSession();
    }

    // The session expired or was removed on the server
    public void clearSession() {
        settings.setSession(null, null);
        settings.setDeviceId(null);
        Store.get(context).disconnect();
    }

    public String url(String path) {
        return getServerUrl() + "/api/" + path;
    }

    public String getAuthorization() {
        return "Bearer " + settings.getToken();
    }

    public FetchDataTask request(String path) {
        return request("GET", path, null);
    }

    public FetchDataTask request(String method, String path, @Nullable JSONObject body) {
        var task = FetchDataTask.with(context)
                       .load(url(path))
                       .method(method)
                       .header("Authorization", getAuthorization())
                       .header("Accept-Language",
                           context.getResources().getConfiguration().getLocales().get(0).toLanguageTag());
        if (body != null)
            task.header("Content-Type", "application/json").body(body.toString());
        return task;
    }

    public static JSONObject parse(byte[] data) throws JSONException {
        return new JSONObject(new String(data, StandardCharsets.UTF_8));
    }

    public static boolean isUnauthorized(Exception exception) {
        return exception instanceof FetchException fetchException && fetchException.getStatus() == 401;
    }

    public static int getStatus(Exception exception) {
        return exception instanceof FetchException fetchException ? fetchException.getStatus() : 0;
    }
}

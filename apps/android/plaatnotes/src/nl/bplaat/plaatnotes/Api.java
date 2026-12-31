/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import android.content.Context;
import android.net.Uri;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

// The session with the PlaatNotes server and the requests to its API
public class Api {
    private static final int PAGE_LIMIT = 50;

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

    public void login(String serverUrl, String token, String userId) {
        settings.setServerUrl(serverUrl);
        settings.setSession(token, userId);
        Push.register(context);
    }

    // Remove this device and the session from the server, the app forgets them even when the server can't be reached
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

    // Load all pages of a list, the server sends at most 50 items at once
    public void loadAll(
        String path, @Nullable String query, Consumer<List<JSONObject>> onLoad, FetchDataTask.OnErrorListener onError) {
        loadPage(path, query, 1, new ArrayList<>(), onLoad, onError);
    }

    private void loadPage(String path, @Nullable String query, int page, List<JSONObject> items,
        Consumer<List<JSONObject>> onLoad, FetchDataTask.OnErrorListener onError) {
        var uri = Uri.parse(path)
                      .buildUpon()
                      .appendQueryParameter("page", String.valueOf(page))
                      .appendQueryParameter("limit", String.valueOf(PAGE_LIMIT));
        if (query != null && !query.isEmpty())
            uri.appendQueryParameter("q", query);
        request(uri.build().toString())
            .then(
                data
                -> {
                    try {
                        var json = parse(data);
                        var list = json.getJSONArray("data");
                        for (var i = 0; i < list.length(); i++)
                            items.add(list.getJSONObject(i));
                        if (list.length() == PAGE_LIMIT
                            && items.size() < json.getJSONObject("pagination").getInt("total")) {
                            loadPage(path, query, page + 1, items, onLoad, onError);
                        } else {
                            onLoad.accept(items);
                        }
                    } catch (JSONException exception) {
                        onError.onError(exception);
                    }
                },
                onError)
            .fetch();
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

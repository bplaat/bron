/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa;

import java.nio.charset.StandardCharsets;

import android.content.Context;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// Two-way sync of the vault with the Plaat2FA server
public final class Sync {
    public static interface OnDoneListener {
        /// Called with null when synced or the string resource of the error
        void onDone(@Nullable Integer errorMessage);
    }

    private static final String TAG = "Sync";
    private static boolean running = false;
    private static boolean again = false;

    private Sync() {}

    /// Sync when connected, a sync that is requested while syncing runs after it
    public static void run(Context context, @Nullable OnDoneListener onDone) {
        var vault = Vault.get(context);
        var serverUrl = vault.getServerUrl();
        if (!vault.isConnected() || serverUrl == null) {
            if (onDone != null)
                onDone.onDone(null);
            return;
        }
        if (running) {
            again = true;
            if (onDone != null)
                onDone.onDone(null);
            return;
        }

        JSONObject body;
        try {
            body = vault.createSyncBody();
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
        running = true;
        FetchDataTask.with(context)
            .load(serverUrl + "/api/users/" + vault.getUserId() + "/sync")
            .method("POST")
            .header("Authorization", "Bearer " + vault.getToken())
            .header("Content-Type", "application/json")
            .body(body.toString())
            .then(
                data
                -> {
                    try {
                        vault.applySync(body, new JSONObject(new String(data, StandardCharsets.UTF_8)));
                        if (Vault.isFullSyncBody(body))
                            again = true;
                        finish(context, onDone, null);
                    } catch (JSONException exception) {
                        // JSON errors contain the parsed text, which can hold secrets, so they are logged without it
                        Log.e(TAG, "Can't parse sync response");
                        finish(context, onDone, R.string.sync_error_message);
                    }
                },
                exception -> {
                    if (exception instanceof FetchException fetchException) {
                        if (fetchException.getStatus() == 401) {
                            vault.disconnect();
                            finish(context, onDone, R.string.sync_logged_out_message);
                        } else {
                            finish(context, onDone, R.string.sync_error_message);
                        }
                        return;
                    }
                    Log.w(TAG, "Can't sync", exception);
                    finish(context, onDone, R.string.sync_offline_message);
                })
            .fetch();
    }

    private static void finish(Context context, @Nullable OnDoneListener onDone, @Nullable Integer errorMessage) {
        running = false;
        if (onDone != null)
            onDone.onDone(errorMessage);
        if (again && errorMessage == null) {
            again = false;
            run(context, null);
        }
        again = false;
    }
}

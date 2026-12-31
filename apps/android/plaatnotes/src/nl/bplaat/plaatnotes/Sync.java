/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import android.content.Context;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// Two-way sync of the notes with the PlaatNotes server, when logged in
public final class Sync {
    public static interface OnDoneListener {
        /// Called with null when synced or the string resource of the error
        void onDone(@Nullable Integer errorMessage);
    }

    private static final String TAG = "Sync";
    private static boolean running = false;
    private static boolean again = false;

    private Sync() {}

    /// Sync when logged in, a sync that is requested while syncing runs after it
    public static void run(Context context, @Nullable OnDoneListener onDone) {
        var api = Api.get(context);
        if (!api.isLoggedIn()) {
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

        var store = Store.get(context);
        JSONObject body;
        try {
            body = store.createSyncBody();
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
        running = true;
        api.request("POST", "users/" + api.getUserId() + "/sync", body)
            .then(
                data
                -> {
                    try {
                        store.applySync(body, Api.parse(data));
                        if (Store.isFullSyncBody(body))
                            again = true;
                        finish(context, onDone, null);
                    } catch (JSONException exception) {
                        Log.e(TAG, "Can't parse sync response", exception);
                        finish(context, onDone, R.string.sync_error_message);
                    }
                },
                exception -> {
                    if (Api.isUnauthorized(exception)) {
                        api.clearSession();
                        finish(context, onDone, R.string.sync_logged_out_message);
                    } else if (Api.getStatus(exception) != 0) {
                        finish(context, onDone, R.string.sync_error_message);
                    } else {
                        Log.w(TAG, "Can't sync", exception);
                        finish(context, onDone, R.string.sync_offline_message);
                    }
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

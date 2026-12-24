/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.Settings;

import org.jspecify.annotations.Nullable;

/** Gets the library of the server, and sends and gets the changes of the user */
public final class Sync {
    /** The changes are done, whether the library is changed */
    public static interface OnSyncedListener {
        void onSynced(boolean isLibraryChanged);
    }

    private static final String TAG = "Sync";
    private static final int PAGE_SIZE = 1000;
    private static final int CHANGES_TIMEOUT = 1500;

    private final Context context;
    private final Session session;
    private final Settings settings;
    private final Database database;
    private final OnSyncedListener onSynced;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final Runnable runner = this::run;
    private final List<Runnable> listeners = new ArrayList<>();
    private boolean isRunning = false;
    private boolean isAgain = false;
    private int errorId = 0;

    Sync(Context context, OnSyncedListener onSynced) {
        this.context = context;
        this.onSynced = onSynced;
        session = Session.getInstance(context);
        settings = new Settings(context);
        database = Database.getInstance(context);
    }

    // MARK: State
    /** The listener is called when a sync starts or is done */
    public void addListener(Runnable listener) {
        listeners.add(listener);
    }

    public void removeListener(Runnable listener) {
        listeners.remove(listener);
    }

    public boolean isRunning() {
        return isRunning;
    }

    /** The string resource of the error of the last sync, or 0 when it succeeded */
    public int getErrorId() {
        return errorId;
    }

    private void notifyListeners() {
        for (var listener : List.copyOf(listeners))
            listener.run();
    }

    // MARK: Running
    /** Syncs after a while, so many changes after each other are sent together */
    public void schedule() {
        handler.removeCallbacks(runner);
        handler.postDelayed(runner, CHANGES_TIMEOUT);
    }

    /** Syncs when logged in, a sync that is requested while syncing runs after it */
    public void run() {
        handler.removeCallbacks(runner);
        var login = session.getLogin();
        if (login == null || login.isExpired())
            return;
        if (isRunning) {
            isAgain = true;
            return;
        }
        isRunning = true;
        notifyListeners();
        executor.execute(() -> {
            updateAccount();
            var oldCursor = database.getLibraryCursor();
            var errorId = sync(login);
            var isLibraryChanged = database.getLibraryCursor() != oldCursor;
            handler.post(() -> onDone(errorId, isLibraryChanged));
        });
    }

    private void onDone(int errorId, boolean isLibraryChanged) {
        isRunning = false;
        this.errorId = errorId;
        if (errorId == 0)
            settings.setSyncedAt(System.currentTimeMillis());
        onSynced.onSynced(isLibraryChanged);
        notifyListeners();
        if (isAgain) {
            isAgain = false;
            if (errorId == 0)
                run();
        }
    }

    private int sync(Session.Login login) {
        try {
            var hasMore = true;
            while (hasMore) {
                var data = fetch(
                    login, "/api/sync/library?cursor=" + database.getLibraryCursor() + "&limit=" + PAGE_SIZE, null);
                synchronized (this) {
                    if (!isCurrent(login))
                        return 0;
                    hasMore = database.applyLibraryPage(data);
                }
            }

            hasMore = true;
            while (hasMore) {
                var changes = database.getUserChanges();
                var data = fetch(login, "/api/users/" + login.userId() + "/sync", changes.body().toString());
                synchronized (this) {
                    if (!isCurrent(login))
                        return 0;
                    database.applyUserChanges(changes, data);
                }
                hasMore = changes.hasMore();
            }
            return 0;
        } catch (Exception exception) {
            // The error of an old login doesn't stop the sync of the new one
            return isCurrent(login) ? onFailed(login, exception) : 0;
        }
    }

    // Returns the string resource of the error
    private int onFailed(Session.Login login, Exception exception) {
        if (exception instanceof FetchException fetchException) {
            Log.e(TAG, "The server refused the sync", exception);
            if (fetchException.getStatus() != 401)
                return R.string.sync_error_message;
            synchronized (this) {
                if (isCurrent(login))
                    session.setLogin(new Session.Login(login.serverUrl(), login.userId(), login.token(), true));
            }
            return R.string.sync_expired_message;
        }
        if (exception instanceof IOException) {
            Log.w(TAG, "Can't reach the server", exception);
            return R.string.sync_offline_message;
        }
        Log.e(TAG, "Can't sync", exception);
        return R.string.sync_error_message;
    }

    // Another account can be logged in while waiting for the server
    private boolean isCurrent(Session.Login login) {
        return login.equals(session.getLogin());
    }

    /** Changes the login, what a running sync still gets for the old account is not saved */
    synchronized void setLogin(Session.@Nullable Login login) {
        session.setLogin(login);
    }

    /**
     * Deletes everything of the account that is not logged in anymore, called in the background. It looks at the login
     * of that moment, so it never deletes the music that a sync of the new account already saved.
     */
    synchronized void updateAccount() {
        database.setAccount(session.getLogin());
    }

    private byte[] fetch(Session.Login login, String path, @Nullable String body) throws Exception {
        var future = new CompletableFuture<byte[]>();
        var task = FetchDataTask.with(context)
                       .load(login.serverUrl() + path)
                       .header("Authorization", "Bearer " + login.token())
                       .then(future::complete, future::completeExceptionally);
        if (body != null)
            task.method("POST").header("Content-Type", "application/json").body(body);
        task.fetch();
        try {
            return future.get();
        } catch (ExecutionException exception) {
            throw exception.getCause() instanceof Exception cause ? cause : exception;
        }
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.File;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.stream.Collectors;

import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.android.fetch.FetchFileTask;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.models.Download;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;

import org.jspecify.annotations.Nullable;

/**
 * Downloads the music that the user keeps offline. A file is first downloaded to a folder of the app, where it can be
 * continued after a restart, and saved in the music folder when it is complete.
 */
public final class Downloads {
    private static final String TAG = "Downloads";
    private static final int MAX_ACTIVE = 2;
    private static final long MIN_FREE_SPACE = 100 * 1024 * 1024;

    private final Context context;
    private final LibraryService libraryService;
    private final Settings settings;
    private final Session session;
    private final Database database;
    private final NetworkState networkState;
    private final File folder;
    private final Handler handler = new Handler(Looper.getMainLooper());
    // One thread, so two files never create the same folder
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final List<Runnable> listeners = new ArrayList<>();

    private final ArrayDeque<String> queue = new ArrayDeque<>();
    // The files that are prepared, downloaded or saved now with their progress, and the tasks that download them
    private final Map<String, Float> active = new HashMap<>();
    private final Map<String, FetchFileTask> tasks = new HashMap<>();
    // The files that are not in the library yet, and that are not tried again
    private final Set<String> savedIds = new HashSet<>();
    private final Set<String> failedIds = new HashSet<>();
    private int savedCount = 0;
    private int errorId = 0;
    private int fileCount = 0;
    private long fileSize = 0;
    private @Nullable Runnable onStopped;

    Downloads(Context context, LibraryService libraryService) {
        this.context = context;
        this.libraryService = libraryService;
        settings = new Settings(context);
        session = Session.getInstance(context);
        database = Database.getInstance(context);
        networkState = NetworkState.getInstance(context);
        folder = new File(context.getNoBackupFilesDir(), "downloads");
    }

    // MARK: State
    /** The listener is called often while downloading */
    public void addListener(Runnable listener) {
        listeners.add(listener);
    }

    public void removeListener(Runnable listener) {
        listeners.remove(listener);
    }

    private void notifyListeners() {
        for (var listener : List.copyOf(listeners))
            listener.run();
    }

    public boolean isRunning() {
        return onStopped != null;
    }

    /** The string resource of why the downloads are stopped, or 0 */
    public int getErrorId() {
        return errorId;
    }

    public int getRemainingCount() {
        return queue.size() + active.size();
    }

    public int getTotalCount() {
        return savedCount + getRemainingCount();
    }

    /** The progress of all files between 0 and 1 */
    public float getProgress() {
        return (savedCount + active.values().stream().reduce(0f, Float::sum)) / Math.max(getTotalCount(), 1);
    }

    public int getFileCount() {
        return fileCount;
    }

    public long getFileSize() {
        return fileSize;
    }

    void setFiles(List<Download> files) {
        fileCount = files.size();
        fileSize = files.stream().mapToLong(Download::size).sum();
        notifyListeners();
    }

    private boolean isNetworkAllowed() {
        return networkState.isOnline() && (!settings.isDownloadWifiOnly() || networkState.isUnmetered());
    }

    // MARK: Queue
    /** Downloads what is missing, the files that failed only with a new try */
    void update(Library library, boolean isNewTry) {
        if (isNewTry)
            failedIds.clear();
        savedIds.removeIf(id -> {
            var track = library.getTrack(id);
            return track == null || track.hasFile();
        });
        var neededIds = new HashSet<String>();
        queue.clear();
        library.pinnedTracks()
            .filter(track -> track.isOnServer() && !track.hasFile() && !track.isCatalog())
            .forEach(track -> {
                var id = track.id();
                if (neededIds.add(id) && !active.containsKey(id) && !savedIds.contains(id) && !failedIds.contains(id))
                    queue.add(id);
            });
        for (var id : List.copyOf(tasks.keySet())) {
            if (!neededIds.contains(id))
                cancel(id);
        }

        if (isRunning())
            startDownloads();
        else if (!queue.isEmpty())
            startService();
        notifyListeners();
    }

    private void startService() {
        errorId = 0;
        var login = session.getLogin();
        // A job waits for the network itself
        var isPossible = isNetworkAllowed() || Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE;
        if (login != null && !login.isExpired() && isPossible)
            DownloadService.start(context, settings.isDownloadWifiOnly());
    }

    /** Called by the service, which stays alive until the downloads are stopped */
    void run(Runnable onStopped) {
        this.onStopped = onStopped;
        savedCount = 0;
        notifyListeners();
        startDownloads();
    }

    /** Stops for now, the files are continued the next time */
    void stop() {
        for (var id : List.copyOf(tasks.keySet())) {
            cancel(id);
            queue.addFirst(id);
        }
        var onStopped = this.onStopped;
        this.onStopped = null;
        if (onStopped != null)
            onStopped.run();
        notifyListeners();
    }

    /** Stops when the settings or network don't allow it anymore */
    void onNetworkChanged(Library library) {
        if (isRunning() && !isNetworkAllowed())
            stop();
        update(library, false);
    }

    private void stopWithError(int errorId) {
        this.errorId = errorId;
        stop();
    }

    private void cancel(String id) {
        var task = tasks.remove(id);
        if (task != null)
            task.cancel();
        active.remove(id);
    }

    // MARK: Downloading
    private void startDownloads() {
        while (isRunning() && active.size() < MAX_ACTIVE && !queue.isEmpty()) {
            var id = queue.remove();
            active.put(id, 0f);
            inBackground(id, () -> prepare(id));
        }
        if (isRunning() && active.isEmpty())
            stop();
    }

    private interface Work {
        Runnable run() throws Exception;
    }

    // Runs the work in the background and what it returns on the main thread
    private void inBackground(String id, Work work) {
        executor.execute(() -> {
            Runnable next;
            try {
                next = work.run();
            } catch (Exception exception) {
                next = () -> onFailed(id, exception);
            }
            handler.post(next);
        });
    }

    private Runnable prepare(String id) throws IOException {
        var file = database.getServerFile(id);
        if (file == null || !MusicFolder.isValidPath(file.fileName()))
            throw new IllegalArgumentException("Can't save " + (file != null ? file.fileName() : id));
        if (!MusicFolder.isWritable(context, settings.getDownloadFolder()))
            return () -> onStorageError(id, R.string.downloads_folder_message);
        if (!folder.isDirectory() && !folder.mkdirs())
            return () -> onStorageError(id, R.string.downloads_folder_message);
        // The file is there twice while it is saved
        if (folder.getUsableSpace() < file.size() * 2 + MIN_FREE_SPACE)
            return () -> onStorageError(id, R.string.downloads_space_message);
        return () -> download(id, file);
    }

    private void onStorageError(String id, int errorId) {
        active.remove(id);
        stopWithError(errorId);
    }

    private void download(String id, Database.ServerFile file) {
        var login = session.getLogin();
        if (!isRunning() || login == null) {
            active.remove(id);
            return;
        }
        var url = login.serverUrl() + "/api/tracks/" + id + "/file";
        var target = new File(folder, id);
        var task = FetchFileTask.with(context)
                       .load(url)
                       .into(target)
                       .progress((downloaded, total) -> {
                           active.put(id, Math.min((float)downloaded / Math.max(file.size(), 1), 1));
                           notifyListeners();
                       })
                       .then(() -> {
                           tasks.remove(id);
                           inBackground(id, () -> save(id, file, target));
                       }, exception -> onFailed(id, exception));
        session.getHeaders(Uri.parse(url)).forEach(task::header);
        tasks.put(id, task.fetch());
    }

    private Runnable save(String id, Database.ServerFile file, File target) throws IOException {
        try {
            if (target.length() != file.size())
                throw new IllegalStateException("The size of " + file.fileName() + " is wrong");
            database.addDownload(MusicFolder.save(context, settings.getDownloadFolder(), id, target, file.fileName()));
        } finally {
            var unused = target.delete();
        }
        return () -> {
            active.remove(id);
            savedIds.add(id);
            savedCount++;
            libraryService.loadLater();
            startDownloads();
            notifyListeners();
        };
    }

    private void onFailed(String id, Exception exception) {
        Log.e(TAG, "Can't download " + id, exception);
        tasks.remove(id);
        active.remove(id);
        if (exception instanceof FetchException fetchException && fetchException.getStatus() == 401) {
            stopWithError(R.string.sync_expired_message);
            // Marks the login as expired
            libraryService.sync().run();
        } else if (exception instanceof IOException && !(exception instanceof FetchException)) {
            // Without network or storage the other files fail too
            queue.addFirst(id);
            stopWithError(R.string.downloads_error_message);
        } else {
            failedIds.add(id);
            startDownloads();
        }
    }

    // MARK: Deleting
    private void deletePartFiles(String id) {
        var files = folder.listFiles((parent, name) -> name.startsWith(id));
        for (var file : files != null ? files : new File[0]) {
            var unused = file.delete();
        }
    }

    /** Stops the downloads of an account that logs out, the files that are complete stay */
    void clear() {
        stop();
        queue.clear();
        errorId = 0;
        executor.execute(() -> deletePartFiles(""));
    }

    /** Deletes the downloaded files of a queue, except the ones that are in another queue that is kept offline */
    void delete(Queue queue, Library library) {
        var ids = queue.tracks().stream().map(track -> track.id()).collect(Collectors.toSet());
        library.pinnedTracks().forEach(track -> ids.remove(track.id()));
        executor.execute(() -> {
            ids.forEach(this::deletePartFiles);
            for (var download : database.getDownloads()) {
                if (ids.contains(download.trackId())) {
                    MusicFolder.delete(context, download);
                    database.deleteDownload(download.trackId());
                }
            }
            handler.post(() -> {
                savedIds.removeAll(ids);
                libraryService.load();
            });
        });
    }
}

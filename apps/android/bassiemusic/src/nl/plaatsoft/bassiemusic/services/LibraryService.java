/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import java.util.function.UnaryOperator;
import java.util.stream.Collectors;

import android.content.Context;
import android.database.ContentObserver;
import android.os.Handler;
import android.os.Looper;
import android.provider.MediaStore;
import androidx.core.content.ContextCompat;

import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.ServerTrack;
import nl.plaatsoft.bassiemusic.models.UserData;

import org.jspecify.annotations.Nullable;

/**
 * Keeps the music library up to date with the device and the server, for all activities and the playback service. All
 * changes of the user go through it.
 */
public class LibraryService {
    // The media store changes many times after each other when files are scanned or downloaded
    private static final int CHANGES_TIMEOUT = 1000;
    private static final int DOWNLOADS_TIMEOUT = 10_000;

    private record LoadedLibrary(Library library, UserData userData) {}

    private static @Nullable LibraryService instance;

    private final Context context;
    private final Session session;
    private final Settings settings;
    private final Database database;
    private final NetworkState networkState;
    private final Sync sync;
    private final Downloads downloads;
    private final ArtistPhotos artistPhotos;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final Runnable loadChanges = this::load;
    private final List<Consumer<Library>> listeners = new ArrayList<>();
    // Also read by the threads that load the music for the player
    private volatile @Nullable Library library;
    private boolean isLoading = false;
    private boolean isLoadScheduled = false;
    // The changes of the user that are already shown, but not saved yet
    private int unsavedCount = 0;

    private LibraryService(Context context) {
        this.context = context;
        session = Session.getInstance(context);
        settings = new Settings(context);
        database = Database.getInstance(context);
        networkState = NetworkState.getInstance(context);
        sync = new Sync(context, this::onSynced);
        downloads = new Downloads(context, this);
        artistPhotos = new ArtistPhotos(context, settings);
        networkState.addListener(this::onNetworkChanged);
        context.getContentResolver().registerContentObserver(
            MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, true, new ContentObserver(handler) {
                @Override
                public void onChange(boolean selfChange) {
                    loadLater();
                }
            });
    }

    public static LibraryService getInstance(Context context) {
        if (instance == null)
            instance = new LibraryService(context.getApplicationContext());
        return instance;
    }

    public Sync sync() {
        return sync;
    }

    public Downloads downloads() {
        return downloads;
    }

    // MARK: Library
    /** The listener is called with the loaded library and each time when it changes */
    public void addListener(Consumer<Library> listener) {
        listeners.add(listener);
        if (library != null)
            listener.accept(library);
        else if (!isLoading)
            load();
    }

    public void removeListener(Consumer<Library> listener) {
        listeners.remove(listener);
    }

    private void notifyListeners(Library library) {
        for (var listener : List.copyOf(listeners))
            listener.accept(library);
    }

    public @Nullable Library getLibrary() {
        return library;
    }

    /** Calls the runnable once when there is a library */
    public void whenLoaded(Runnable runnable) {
        if (library != null)
            runnable.run();
        else
            loadAsync().addListener(runnable, ContextCompat.getMainExecutor(context));
    }

    /** Loads the library again in the background */
    public void load() {
        var unused = loadAsync();
    }

    /** Loads the library again when the changes are done, or now and then while there are many downloads */
    void loadLater() {
        var isDownloading = downloads.isRunning();
        if (isDownloading && isLoadScheduled)
            return;
        handler.removeCallbacks(loadChanges);
        handler.postDelayed(loadChanges, isDownloading ? DOWNLOADS_TIMEOUT : CHANGES_TIMEOUT);
        isLoadScheduled = true;
    }

    public ListenableFuture<Library> loadAsync() {
        handler.removeCallbacks(loadChanges);
        isLoadScheduled = false;
        isLoading = true;
        return Futures.transform(Futures.submit(this::readLibrary, executor), loaded -> {
            isLoading = false;
            return setLibrary(loaded);
        }, ContextCompat.getMainExecutor(context));
    }

    private LoadedLibrary readLibrary() {
        var localTracks = MediaStoreReader.readTracks(context);
        var files = database.getDownloads();
        handler.post(() -> downloads.setFiles(files));
        var login = session.getLogin();
        List<ServerTrack> serverTracks = List.of();
        if (login != null) {
            // A downloaded file can be deleted by the user, or not be in the media store
            var paths = localTracks.stream().map(track -> track.relativePath()).collect(Collectors.toSet());
            serverTracks = database.getServerTracks(login.serverUrl(),
                files.stream()
                    .filter(file -> paths.contains(file.path()) || MusicFolder.exists(context, file.uri()))
                    .collect(Collectors.toList()));
        }
        var library = Library.of(localTracks, serverTracks, artistPhotos::getPhoto);
        var oldLibrary = this.library;
        if (oldLibrary != null) {
            if (library.tracks().equals(oldLibrary.tracks()) && library.artists().equals(oldLibrary.artists()))
                library = oldLibrary;
            else
                library.addOldIds(oldLibrary);
        }
        return new LoadedLibrary(library, database.getUserData());
    }

    private Library setLibrary(LoadedLibrary loaded) {
        var oldLibrary = this.library;
        var userData = oldLibrary != null && unsavedCount > 0 ? oldLibrary.userData() : loaded.userData();
        var library = withServer(loaded.library()).withUserData(userData);
        this.library = library;

        // The playing track and queue have another ID when they are found on the server, or after logging out
        var track = library.getTrack(settings.getPlayingTrackId());
        if (track != null)
            settings.setPlayingTrackId(track.id());
        var queue = library.getQueue(settings.getPlayingQueueId());
        if (queue != null)
            settings.setPlayingQueueId(queue.id());

        notifyListeners(library);
        downloads.update(library, false);
        artistPhotos.lookUp(library, this::load);
        return library;
    }

    /** Looks up the photos of the artists on the device again, after other Spotify credentials */
    public void lookUpArtistPhotos() {
        if (library != null)
            artistPhotos.lookUp(library, this::load);
    }

    private Library withServer(Library library) {
        var login = session.getLogin();
        return library.withServer(login != null, login != null && !login.isExpired() && networkState.isOnline());
    }

    private void updateServer() {
        if (library != null) {
            library = withServer(library);
            notifyListeners(library);
        }
    }

    private void onNetworkChanged() {
        updateServer();
        if (networkState.isOnline())
            sync.schedule();
        updateDownloads();
    }

    /** Uses the changed settings or network for the downloads */
    public void updateDownloads() {
        if (library != null)
            downloads.onNetworkChanged(library);
    }

    // MARK: Account
    public void login(String serverUrl, String userId, String token) {
        sync.setLogin(new Session.Login(serverUrl, userId, token, false));
        executor.execute(sync::updateAccount);
        load();
        sync.run();
    }

    /** The music of the server disappears, the files on the device stay */
    public void logout() {
        var login = session.getLogin();
        if (login == null)
            return;
        FetchDataTask.with(context)
            .load(login.serverUrl() + "/api/auth/logout")
            .method("POST")
            .header("Authorization", "Bearer " + login.token())
            .then(data -> {}, exception -> {})
            .fetch();
        sync.setLogin(null);
        settings.setSyncedAt(0);
        downloads.clear();
        executor.execute(sync::updateAccount);
        load();
    }

    private void onSynced(boolean isLibraryChanged) {
        // The login can be expired now
        updateServer();
        if (isLibraryChanged)
            load();
        else
            saveUserData(() -> {});
        if (library != null)
            downloads.update(library, true);
    }

    // MARK: User data
    /** Whether there are changes that the server doesn't have yet */
    public boolean hasUnsyncedChanges() {
        return unsavedCount > 0 || database.hasUserChanges();
    }

    // Shows the change right away, and reads everything again when it is saved
    private void changeUserData(UnaryOperator<UserData> change, Runnable save) {
        if (library != null) {
            library = library.withUserData(change.apply(library.userData()));
            notifyListeners(library);
        }
        saveUserData(save);
        sync.schedule();
    }

    private void saveUserData(Runnable save) {
        unsavedCount++;
        executor.execute(() -> {
            save.run();
            var userData = database.getUserData();
            handler.post(() -> {
                unsavedCount--;
                if (unsavedCount > 0 || library == null || library.userData().equals(userData))
                    return;
                library = library.withUserData(userData);
                notifyListeners(library);
                downloads.update(library, false);
            });
        });
    }

    /** Likes or unlikes a track, album or artist of the server */
    public void setLiked(String itemType, String itemId, boolean isLiked) {
        changeUserData(userData
            -> userData.withLikedIds(UserData.with(userData.likedIds(), itemId, isLiked)),
            () -> database.setLiked(itemType, itemId, isLiked));
    }

    public void savePlaylist(Playlist playlist) {
        changeUserData(userData -> {
            var playlists = new ArrayList<>(userData.playlists());
            playlists.removeIf(other -> other.id().equals(playlist.id()));
            playlists.add(playlist);
            playlists.sort((a, b) -> a.name().compareToIgnoreCase(b.name()));
            return userData.withPlaylists(playlists);
        }, () -> database.savePlaylist(playlist));
    }

    /** Also deletes its downloaded files when it is kept offline */
    public void deletePlaylist(Playlist playlist) {
        var queue = library != null ? library.getQueue(playlist.queueId()) : null;
        if (queue != null && library != null && library.isPinned(queue.id()))
            setPinned(queue, false);
        changeUserData(userData -> {
            var playlists = new ArrayList<>(userData.playlists());
            playlists.removeIf(other -> other.id().equals(playlist.id()));
            return userData.withPlaylists(playlists);
        }, () -> database.deletePlaylist(playlist.id()));
    }

    /** Remembers that a track of the server is played */
    void addPlay(String trackId, Instant playedAt) {
        saveUserData(() -> database.addPlay(trackId, playedAt));
        sync.schedule();
    }

    /** Keeps a queue offline or not anymore, which deletes its downloaded files */
    public void setPinned(Queue queue, boolean isPinned) {
        changeUserData(userData
            -> userData.withPinnedQueueIds(UserData.with(userData.pinnedQueueIds(), queue.id(), isPinned)),
            () -> database.setPinned(queue.id(), isPinned));
        if (library != null) {
            downloads.update(library, true);
            if (!isPinned)
                downloads.delete(queue, library);
        }
    }
}

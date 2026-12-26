/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.stream.Collectors;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.models.ArtistInfo;
import nl.plaatsoft.bassiemusic.models.Identity;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Track;

import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/**
 * Photos of the artists of the music on the device, from Spotify with the app of the user. The server finds the photos
 * of its own artists. A found photo is kept in a file, an empty file means that Spotify doesn't know the artist.
 */
public final class ArtistPhotos {
    private static final String TAG = "ArtistPhotos";
    private static final String TOKEN_URL = "https://accounts.spotify.com/api/token";
    private static final String SEARCH_URL = "https://api.spotify.com/v1/search";
    // Artists without a photo are looked up again after this time
    private static final long RETRY_AFTER = 30L * 24 * 60 * 60 * 1000;
    // Stays below the rate limit of Spotify
    private static final long LOOKUP_INTERVAL = 200;
    // The photo nearest above the size of the large covers
    private static final int MIN_IMAGE_SIZE = 512;
    private static final List<String> SKIPPED_ARTISTS =
        List.of(ArtistInfo.localId(Identity.VARIOUS_ARTISTS), ArtistInfo.localId(Identity.UNKNOWN_ARTIST));

    /** An image of an artist at Spotify */
    public record Image(String url, int width) {}

    private final Context context;
    private final Settings settings;
    private final File folder;
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final AtomicBoolean isRunning = new AtomicBoolean();

    public ArtistPhotos(Context context, Settings settings) {
        this.context = context;
        this.settings = settings;
        folder = new File(context.getFilesDir(), "artist-photos");
    }

    /** The photo of an artist on the device, null when there is none */
    public @Nullable Uri getPhoto(String artistId) {
        var file = file(artistId);
        return file.length() > 0 ? Uri.fromFile(file) : null;
    }

    /** Looks up the artists on the device without a photo in the background, calls onFound when photos were found */
    public void lookUp(Library library, Runnable onFound) {
        var clientId = settings.getSpotifyClientId();
        var clientSecret = settings.getSpotifyClientSecret();
        if (clientId == null || clientSecret == null)
            return;
        var now = System.currentTimeMillis();
        var artists = library.artists()
                          .stream()
                          .filter(artist -> !Track.isServerId(artist.id()) && artist.info().coverUri() == null)
                          .filter(artist -> !SKIPPED_ARTISTS.contains(artist.id()))
                          .filter(artist -> {
                              var file = file(artist.id());
                              return !file.exists() || now - file.lastModified() > RETRY_AFTER;
                          })
                          .map(artist -> artist.info())
                          .collect(Collectors.toList());
        if (artists.isEmpty() || !isRunning.compareAndSet(false, true))
            return;
        executor.execute(() -> {
            var found = 0;
            try {
                var token = fetchToken(clientId, clientSecret);
                for (var artist : artists) {
                    var photo = findPhoto(token, artist.name());
                    save(file(artist.id()), photo != null ? photo : new byte[0]);
                    if (photo != null)
                        found++;
                    Thread.sleep(LOOKUP_INTERVAL);
                }
            } catch (Exception exception) {
                // Tried again when the library loads again
                Log.w(TAG, "Can't look up artist photos at Spotify", exception);
            } finally {
                isRunning.set(false);
            }
            if (found > 0)
                handler.post(onFound);
        });
    }

    /** The image of the first artist with the same name, the smallest that is large enough, else the largest */
    public static @Nullable Image bestImage(String name, List<String> names, List<List<Image>> images) {
        var identity = Identity.of(name);
        for (var i = 0; i < names.size(); i++) {
            if (!Identity.of(names.get(i)).equals(identity) || images.get(i).isEmpty())
                continue;
            var sorted = new ArrayList<>(images.get(i));
            sorted.sort((a, b) -> Integer.compare(a.width(), b.width()));
            return sorted.stream()
                .filter(image -> image.width() >= MIN_IMAGE_SIZE)
                .findFirst()
                .orElse(sorted.get(sorted.size() - 1));
        }
        return null;
    }

    private String fetchToken(String clientId, String clientSecret) throws Exception {
        var body =
            "grant_type=client_credentials&client_id=" + encode(clientId) + "&client_secret=" + encode(clientSecret);
        var response = new JSONObject(new String(fetch(FetchDataTask.with(context)
                                                         .load(TOKEN_URL)
                                                         .method("POST")
                                                         .header("Content-Type", "application/x-www-form-urlencoded")
                                                         .body(body)),
            StandardCharsets.UTF_8));
        return response.getString("access_token");
    }

    private byte @Nullable[] findPhoto(String token, String name) throws Exception {
        var url = SEARCH_URL + "?type=artist&limit=10&q=" + encode(name);
        var items = new JSONObject(
            new String(fetch(FetchDataTask.with(context).load(url).header("Authorization", "Bearer " + token)),
                StandardCharsets.UTF_8))
                        .getJSONObject("artists")
                        .getJSONArray("items");
        var names = new ArrayList<String>();
        var images = new ArrayList<List<Image>>();
        for (var i = 0; i < items.length(); i++) {
            var item = items.getJSONObject(i);
            names.add(item.getString("name"));
            var itemImages = item.getJSONArray("images");
            var list = new ArrayList<Image>();
            for (var j = 0; j < itemImages.length(); j++) {
                var image = itemImages.getJSONObject(j);
                list.add(new Image(image.getString("url"), image.optInt("width")));
            }
            images.add(list);
        }
        var image = bestImage(name, names, images);
        return image != null ? fetch(FetchDataTask.with(context).load(image.url())) : null;
    }

    private static byte[] fetch(FetchDataTask task) throws Exception {
        var future = new CompletableFuture<byte[]>();
        task.then(future::complete, future::completeExceptionally).fetch();
        try {
            return future.get();
        } catch (ExecutionException exception) {
            throw exception.getCause() instanceof Exception cause ? cause : exception;
        }
    }

    private File file(String artistId) {
        try {
            var hash = MessageDigest.getInstance("SHA-256").digest(artistId.getBytes(StandardCharsets.UTF_8));
            var name = new StringBuilder();
            for (var b : hash)
                name.append(String.format("%02x", b));
            return new File(folder, name.toString());
        } catch (NoSuchAlgorithmException exception) {
            throw new IllegalStateException(exception);
        }
    }

    // Written next to it first, so a photo is never half there
    private void save(File file, byte[] data) throws IOException {
        Files.createDirectories(folder.toPath());
        var temp = new File(folder, file.getName() + ".tmp");
        Files.write(temp.toPath(), data);
        Files.move(temp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
    }

    private static String encode(String value) {
        return Uri.encode(value);
    }
}

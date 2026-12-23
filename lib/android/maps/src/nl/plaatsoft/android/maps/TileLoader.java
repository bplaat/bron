/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.maps;

import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import android.content.Context;
import android.graphics.Bitmap;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;

import nl.plaatsoft.android.fetch.FetchImageTask;

import org.jspecify.annotations.Nullable;

/// Loads the visible tiles a few at a time, the fetch library keeps them in memory and in the cache directory
class TileLoader {
    record Tile(int zoom, int x, int y) {}

    private static final String TAG = "TileLoader";
    // Tile servers don't want more connections from one user
    private static final int MAX_LOADING = 2;
    private static final long MAX_AGE = 7 * 24 * 60 * 60 * 1000L;
    private static final long RETRY_DELAY = 15_000;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Context context;
    private final TileSource source;
    private final Runnable onChange;
    private final Set<Tile> loading = new HashSet<>();
    private final Map<Tile, Long> failed = new HashMap<>();
    private List<Tile> visible = List.of();

    TileLoader(Context context, TileSource source, Runnable onChange) {
        this.context = context;
        this.source = source;
        this.onChange = onChange;
    }

    @Nullable
    Bitmap getLoaded(Tile tile) {
        return FetchImageTask.getCached(url(tile));
    }

    /// Load these tiles in this order instead of the previous ones, the listener is called for every loaded tile
    void load(List<Tile> visible) {
        this.visible = visible;
        loadNext();
    }

    private void loadNext() {
        for (var tile : visible) {
            if (loading.size() >= MAX_LOADING)
                return;
            var failedAt = failed.get(tile);
            var isFailed = failedAt != null && SystemClock.elapsedRealtime() - failedAt < RETRY_DELAY;
            if (!isFailed && !loading.contains(tile) && getLoaded(tile) == null)
                load(tile);
        }
    }

    private void load(Tile tile) {
        loading.add(tile);
        FetchImageTask.with(context)
            .load(url(tile))
            .header("User-Agent", source.userAgent())
            .maxAge(MAX_AGE)
            .transparent()
            .then(
                image
                -> {
                    loading.remove(tile);
                    failed.remove(tile);
                    onChange.run();
                    loadNext();
                },
                exception -> {
                    Log.w(TAG, "Can't load " + tile, exception);
                    loading.remove(tile);
                    failed.put(tile, SystemClock.elapsedRealtime());
                    handler.postDelayed(onChange, RETRY_DELAY);
                    loadNext();
                })
            .fetch();
    }

    private String url(Tile tile) {
        return source.url()
            .replace("{z}", String.valueOf(tile.zoom()))
            .replace("{x}", String.valueOf(tile.x()))
            .replace("{y}", String.valueOf(tile.y()));
    }
}

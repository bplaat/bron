/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.time.Instant;

import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;

import org.jspecify.annotations.Nullable;

/** Counts a track as played when half of it or four minutes are really listened, just like the web app */
class PlayCounter implements Player.Listener {
    static interface OnPlayListener {
        void onPlay(MediaItem mediaItem, Instant playedAt);
    }

    private static final long MAX_LISTEN_TIME = 4 * 60 * 1000;

    private final Player player;
    private final OnPlayListener onPlay;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable count = this::count;
    private long listened = 0;
    private long startTime = 0;
    private @Nullable Instant playedAt;
    private boolean isCounted = false;

    PlayCounter(Player player, OnPlayListener onPlay) {
        this.player = player;
        this.onPlay = onPlay;
    }

    @Override
    public void onMediaItemTransition(@Nullable MediaItem mediaItem, int reason) {
        listened = 0;
        startTime = SystemClock.elapsedRealtime();
        playedAt = null;
        isCounted = false;
        update(player.isPlaying());
    }

    @Override
    public void onIsPlayingChanged(boolean isPlaying) {
        if (!isPlaying && playedAt != null)
            listened += SystemClock.elapsedRealtime() - startTime;
        update(isPlaying);
    }

    private void update(boolean isPlaying) {
        handler.removeCallbacks(count);
        if (!isPlaying || isCounted)
            return;
        startTime = SystemClock.elapsedRealtime();
        if (playedAt == null)
            playedAt = Instant.now();
        var mediaItem = player.getCurrentMediaItem();
        var duration = mediaItem != null ? mediaItem.mediaMetadata.durationMs : null;
        if (duration != null)
            handler.postDelayed(count, Math.max(Math.min(duration / 2, MAX_LISTEN_TIME) - listened, 0));
    }

    private void count() {
        var mediaItem = player.getCurrentMediaItem();
        if (mediaItem == null || playedAt == null)
            return;
        isCounted = true;
        onPlay.onPlay(mediaItem, playedAt);
    }

    void release() {
        handler.removeCallbacks(count);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.ArrayList;
import java.util.function.Predicate;

import androidx.media3.common.C;
import androidx.media3.common.ForwardingPlayer;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;
import androidx.media3.common.Timeline;

import org.jspecify.annotations.Nullable;

/**
 * A player that skips the music that can't be played, and goes back and forward through the played music when it is
 * shuffling
 */
public class HistoryPlayer extends ForwardingPlayer {
    private final Predicate<MediaItem> isPlayable;
    private final ArrayList<String> history = new ArrayList<>();
    private int historyIndex = -1;

    @SuppressWarnings("this-escape")
    public HistoryPlayer(Player player, Predicate<MediaItem> isPlayable) {
        super(player);
        this.isPlayable = isPlayable;
        addListener(new Player.Listener() {
            @Override
            public void onTimelineChanged(Timeline timeline, int reason) {
                // The history belongs to the queue that is replaced
                if (reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED) {
                    history.clear();
                    historyIndex = -1;
                }
            }

            @Override
            public void onMediaItemTransition(@Nullable MediaItem mediaItem, int reason) {
                if (mediaItem != null)
                    addToHistory(mediaItem.mediaId);
            }
        });
    }

    private void addToHistory(String mediaId) {
        if (historyIndex != -1 && history.get(historyIndex).equals(mediaId))
            return;
        history.subList(historyIndex + 1, history.size()).clear();
        history.add(mediaId);
        historyIndex++;
    }

    public boolean seekInHistory(int offset) {
        var index = historyIndex + offset;
        if (index < 0 || index >= history.size())
            return false;
        for (var i = 0; i < getMediaItemCount(); i++) {
            if (getMediaItemAt(i).mediaId.equals(history.get(index)) && isPlayable.test(getMediaItemAt(i))) {
                historyIndex = index;
                seekTo(i, 0);
                return true;
            }
        }
        return false;
    }

    /** Seeks to the first music before or after the current one that can be played, in one time */
    public boolean seekToPlayable(boolean isForward) {
        var timeline = getCurrentTimeline();
        var window = new Timeline.Window();
        // Going to another track also leaves the repeated one
        var repeatMode = getRepeatMode() == REPEAT_MODE_ONE ? REPEAT_MODE_ALL : getRepeatMode();
        var index = getCurrentMediaItemIndex();
        for (var i = 0; i < timeline.getWindowCount(); i++) {
            index = isForward ? timeline.getNextWindowIndex(index, repeatMode, getShuffleModeEnabled())
                              : timeline.getPreviousWindowIndex(index, repeatMode, getShuffleModeEnabled());
            if (index == C.INDEX_UNSET)
                return false;
            if (isPlayable.test(timeline.getWindow(index, window).mediaItem)) {
                seekTo(index, 0);
                return true;
            }
        }
        return false;
    }

    @Override
    public void seekToPrevious() {
        var isRestart = getCurrentPosition() > getMaxSeekToPreviousPosition();
        if (isRestart)
            super.seekToPrevious();
        else if (!getShuffleModeEnabled() || !seekInHistory(-1))
            seekToPlayable(false);
    }

    @Override
    public void seekToNext() {
        if (!getShuffleModeEnabled() || !seekInHistory(1))
            seekToPlayable(true);
    }
}

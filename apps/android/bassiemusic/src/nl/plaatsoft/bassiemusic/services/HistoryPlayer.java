/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.ArrayList;

import androidx.media3.common.ForwardingPlayer;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;

import org.jspecify.annotations.Nullable;

/** A player that goes back and forward through the played music when it is shuffling */
public class HistoryPlayer extends ForwardingPlayer {
    private final ArrayList<String> history = new ArrayList<>();
    private int historyIndex = -1;

    @SuppressWarnings("this-escape")
    public HistoryPlayer(Player player) {
        super(player);
        addListener(new Player.Listener() {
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
            if (getMediaItemAt(i).mediaId.equals(history.get(index))) {
                historyIndex = index;
                seekTo(i, 0);
                return true;
            }
        }
        return false;
    }

    @Override
    public void seekToPrevious() {
        var isRestart = getCurrentPosition() > getMaxSeekToPreviousPosition();
        if (isRestart || !getShuffleModeEnabled() || !seekInHistory(-1))
            super.seekToPrevious();
    }

    @Override
    public void seekToNext() {
        if (!getShuffleModeEnabled() || !seekInHistory(1))
            super.seekToNext();
    }
}

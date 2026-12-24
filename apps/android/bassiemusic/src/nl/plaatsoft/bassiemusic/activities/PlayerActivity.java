/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.function.Consumer;

import android.content.ComponentName;
import android.os.Bundle;
import androidx.core.content.ContextCompat;
import androidx.media3.common.Player;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionError;
import androidx.media3.session.SessionToken;

import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.MusicPlayer;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.LibraryService;
import nl.plaatsoft.bassiemusic.services.PlaybackService;

import org.jspecify.annotations.Nullable;

/** An activity with a music player that shows and plays the music of the library */
public abstract class PlayerActivity extends BaseActivity {
    private final Consumer<Library> libraryListener = this::setLibrary;
    private @SuppressWarnings({"null", "NullAway.Init"}) ListenableFuture<MediaController> controllerFuture;
    private @Nullable MusicPlayer musicPlayer;
    protected @SuppressWarnings({"null", "NullAway.Init"}) LibraryService libraryService;
    protected @Nullable Library library;
    protected @Nullable MediaController controller;

    protected abstract void onLibraryChanged(Library library);

    protected abstract void onPlayingTrackChanged(String trackId);

    protected abstract void onShuffleModeChanged(boolean isShuffling);

    protected abstract void onPlayerInfoClick();

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        libraryService = LibraryService.getInstance(this);
        controllerFuture =
            new MediaController.Builder(this, new SessionToken(this, new ComponentName(this, PlaybackService.class)))
                .buildAsync();
        controllerFuture.addListener(() -> {
            if (!controllerFuture.isCancelled())
                setController(Futures.getUnchecked(controllerFuture));
        }, ContextCompat.getMainExecutor(this));
    }

    @Override
    protected void onDestroy() {
        libraryService.removeListener(libraryListener);
        if (musicPlayer != null)
            musicPlayer.release();
        MediaController.releaseFuture(controllerFuture);
        super.onDestroy();
    }

    protected void connectMusicPlayer(MusicPlayer musicPlayer) {
        this.musicPlayer = musicPlayer;
        musicPlayer.setOnInfoClickListener(this::onPlayerInfoClick);
    }

    protected void connectLibrary() {
        libraryService.addListener(libraryListener);
    }

    private void setLibrary(Library library) {
        this.library = library;
        if (musicPlayer != null)
            musicPlayer.setLibrary(library);
        onLibraryChanged(library);
        // The playing track can have another ID now
        onPlayingTrackChanged(getPlayingTrackId());
    }

    private void setController(MediaController controller) {
        this.controller = controller;
        controller.addListener(new Player.Listener() {
            @Override
            public void onEvents(
                @SuppressWarnings("null") Player player, @SuppressWarnings("null") Player.Events events) {
                if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_TIMELINE_CHANGED))
                    onPlayingTrackChanged(getPlayingTrackId());
                if (events.contains(Player.EVENT_SHUFFLE_MODE_ENABLED_CHANGED))
                    onShuffleModeChanged(player.getShuffleModeEnabled());
                if (events.contains(Player.EVENT_PLAYER_ERROR) && player.getPlayerError() != null)
                    showPlayError();
            }
        });
        if (musicPlayer != null)
            musicPlayer.setController(controller);
        onPlayingTrackChanged(getPlayingTrackId());
    }

    /** The ID of the playing track in the library, or empty when there is none */
    protected String getPlayingTrackId() {
        var mediaItem = controller != null ? controller.getCurrentMediaItem() : null;
        var track = library != null && mediaItem != null ? library.getTrack(mediaItem.mediaId) : null;
        return track != null ? track.id() : "";
    }

    protected void play(Queue queue, int index) {
        if (controller == null)
            return;
        var args = new Bundle();
        args.putString(PlaybackService.EXTRA_QUEUE_ID, queue.id());
        args.putInt(PlaybackService.EXTRA_INDEX, index);
        var result = controller.sendCustomCommand(PlaybackService.COMMAND_PLAY, args);
        result.addListener(() -> {
            if (!result.isCancelled() && Futures.getUnchecked(result).resultCode == SessionError.ERROR_IO)
                showPlayError();
        }, ContextCompat.getMainExecutor(this));
    }

    /** Plays a track that the user chose, it is not skipped when it can't be played */
    protected void playTrack(Queue queue, Track track, int index) {
        if (library != null && !library.isPlayable(track))
            showPlayError();
        else
            play(queue, index);
    }

    private void showPlayError() {
        var isOffline = library != null && !library.isOnline();
        showMessage(isOffline ? R.string.playback_offline_message : R.string.playback_error_message);
    }

    protected void showMessage(int textId) {
        if (!isDestroyed())
            Snackbar.make(findViewById(android.R.id.content), textId, Snackbar.LENGTH_SHORT)
                .setAnchorView(musicPlayer)
                .show();
    }

    protected void playInOrder(Queue queue) {
        if (controller != null)
            controller.setShuffleModeEnabled(false);
        play(queue, 0);
    }

    protected void playShuffled(Queue queue) {
        if (controller != null)
            controller.setShuffleModeEnabled(true);
        play(queue, queue.randomIndex());
    }
}

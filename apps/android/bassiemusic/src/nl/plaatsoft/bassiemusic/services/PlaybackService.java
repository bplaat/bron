/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.List;
import java.util.Objects;
import java.util.stream.Collectors;

import android.app.PendingIntent;
import android.os.Bundle;
import android.util.Log;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.util.Util;
import androidx.media3.datasource.ContentDataSource;
import androidx.media3.datasource.DataSourceBitmapLoader;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.Renderer;
import androidx.media3.exoplayer.audio.MediaCodecAudioRenderer;
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector;
import androidx.media3.exoplayer.source.ProgressiveMediaSource;
import androidx.media3.extractor.DefaultExtractorsFactory;
import androidx.media3.session.CacheBitmapLoader;
import androidx.media3.session.CommandButton;
import androidx.media3.session.DefaultMediaNotificationProvider;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaSession.MediaItemsWithStartPosition;
import androidx.media3.session.MediaSessionService;
import androidx.media3.session.SessionCommand;
import androidx.media3.session.SessionError;
import androidx.media3.session.SessionResult;

import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.models.Music;

/** Plays the music, also in the background with a media notification and headset keys */
public class PlaybackService extends MediaSessionService {
    public static final SessionCommand COMMAND_HISTORY_PREVIOUS = new SessionCommand("history_previous", Bundle.EMPTY);
    public static final SessionCommand COMMAND_HISTORY_NEXT = new SessionCommand("history_next", Bundle.EMPTY);

    private static final int PREVIOUS_RESET_TIMEOUT = 25000;
    private static final int SEEK_SKIP_TIME = 10000;

    private @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;
    private @SuppressWarnings({"null", "NullAway.Init"}) HistoryPlayer player;
    private @SuppressWarnings({"null", "NullAway.Init"}) MediaSession session;

    /** Starts at the music with the ID, or at random music when it doesn't exist */
    public static MediaItemsWithStartPosition createPlaylist(List<Music> music, long musicId, long position) {
        var mediaItems = music.stream().map(Music::toMediaItem).collect(Collectors.toList());
        for (var i = 0; i < music.size(); i++) {
            if (music.get(i).getId() == musicId)
                return new MediaItemsWithStartPosition(mediaItems, i, position);
        }
        return new MediaItemsWithStartPosition(mediaItems, (int)(Math.random() * music.size()), 0);
    }

    @Override
    public void onCreate() {
        super.onCreate();
        settings = new Settings(this);

        // Leave the foreground directly when paused, so the notification can be swiped away
        setForegroundServiceTimeoutMs(0);

        var notificationProvider = new DefaultMediaNotificationProvider(this);
        notificationProvider.setSmallIcon(R.drawable.ic_music_note);
        setMediaNotificationProvider(notificationProvider);

        player = new HistoryPlayer(createPlayer());
        player.setRepeatMode(Player.REPEAT_MODE_ALL);
        player.setShuffleModeEnabled(settings.isShuffling());
        player.addListener(new PlayerListener());

        session =
            new MediaSession.Builder(this, player)
                .setCallback(new SessionCallback())
                // Decode large covers directly at a size that fits, instead of scaling them down afterwards
                .setBitmapLoader(new CacheBitmapLoader(new DataSourceBitmapLoader.Builder(this)
                        .setMaximumOutputDimension(MediaSession.getBitmapDimensionLimit(this))
                        .setMakeShared(true)
                        .build()))
                .setSessionActivity(PendingIntent.getActivity(this, 0,
                    Objects.requireNonNull(getPackageManager().getLaunchIntentForPackage(getPackageName())),
                    PendingIntent.FLAG_IMMUTABLE))
                .setMediaButtonPreferences(List.of(new CommandButton.Builder(CommandButton.ICON_SKIP_BACK_10)
                                                       .setDisplayName(getString(R.string.playback_seek_back_button))
                                                       .setPlayerCommand(Player.COMMAND_SEEK_BACK)
                                                       .setSlots(CommandButton.SLOT_BACK_SECONDARY)
                                                       .build(),
                    new CommandButton.Builder(CommandButton.ICON_SKIP_FORWARD_10)
                        .setDisplayName(getString(R.string.playback_seek_forward_button))
                        .setPlayerCommand(Player.COMMAND_SEEK_FORWARD)
                        .setSlots(CommandButton.SLOT_FORWARD_SECONDARY)
                        .build()))
                .build();
    }

    // Only use the audio parts of ExoPlayer, so R8 removes the others
    private ExoPlayer createPlayer() {
        return new ExoPlayer
            .Builder(this,
                (handler, videoListener, audioListener, textOutput, metadataOutput)
                    -> new Renderer[] {
                        new MediaCodecAudioRenderer(this, MediaCodecSelector.DEFAULT, handler, audioListener)},
                new ProgressiveMediaSource.Factory(()
                                                       -> new ContentDataSource(this),
                    new DefaultExtractorsFactory().setConstantBitrateSeekingEnabled(true)))
            .setAudioAttributes(new AudioAttributes.Builder()
                                    .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                                    .setUsage(C.USAGE_MEDIA)
                                    .build(),
                true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_LOCAL)
            .setMaxSeekToPreviousPositionMs(PREVIOUS_RESET_TIMEOUT)
            .setSeekBackIncrementMs(SEEK_SKIP_TIME)
            .setSeekForwardIncrementMs(SEEK_SKIP_TIME)
            .build();
    }

    @Override
    public MediaSession onGetSession(@SuppressWarnings("null") MediaSession.ControllerInfo controllerInfo) {
        return session;
    }

    @Override
    public void onDestroy() {
        rememberMusic();
        session.release();
        player.release();
        super.onDestroy();
    }

    private void rememberMusic() {
        var mediaItem = player.getCurrentMediaItem();
        if (mediaItem != null && settings.isRememberMusic()) {
            settings.setPlayingMusicId(Long.parseLong(mediaItem.mediaId));
            settings.setPlayingMusicPosition(player.getCurrentPosition());
        }
    }

    // MARK: Player listener
    private class PlayerListener implements Player.Listener {
        private int failedCount = 0;

        @Override
        public void onEvents(@SuppressWarnings("null") Player player, @SuppressWarnings("null") Player.Events events) {
            if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_POSITION_DISCONTINUITY,
                    Player.EVENT_IS_PLAYING_CHANGED))
                rememberMusic();
        }

        @Override
        public void onShuffleModeEnabledChanged(boolean isShuffling) {
            settings.setShuffling(isShuffling);
        }

        @Override
        public void onPlaybackStateChanged(int playbackState) {
            if (playbackState == Player.STATE_READY)
                failedCount = 0;
        }

        // Skip music that can't be played, until all music has failed
        @Override
        public void onPlayerError(@SuppressWarnings("null") PlaybackException exception) {
            Log.e(getPackageName(), "Can't play music", exception);
            if (++failedCount < player.getMediaItemCount()) {
                player.seekToNextMediaItem();
                player.prepare();
            }
        }
    }

    // MARK: Session callback
    private class SessionCallback implements MediaSession.Callback {
        @Override
        public MediaSession.ConnectionResult onConnect(@SuppressWarnings("null") MediaSession session,
            @SuppressWarnings("null") MediaSession.ControllerInfo controller) {
            // Only the app itself can use the history commands
            if (!controller.getPackageName().equals(getPackageName()))
                return MediaSession.Callback.super.onConnect(session, controller);
            return new MediaSession.ConnectionResult.AcceptedResultBuilder(session, controller)
                .setAvailableSessionCommands(MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon()
                        .add(COMMAND_HISTORY_PREVIOUS)
                        .add(COMMAND_HISTORY_NEXT)
                        .build())
                .build();
        }

        @Override
        public ListenableFuture<SessionResult> onCustomCommand(@SuppressWarnings("null") MediaSession session,
            @SuppressWarnings("null") MediaSession.ControllerInfo controller,
            @SuppressWarnings("null") SessionCommand command, @SuppressWarnings("null") Bundle args) {
            if (!command.equals(COMMAND_HISTORY_PREVIOUS) && !command.equals(COMMAND_HISTORY_NEXT))
                return Futures.immediateFuture(new SessionResult(SessionError.ERROR_NOT_SUPPORTED));
            if (player.seekInHistory(command.equals(COMMAND_HISTORY_NEXT) ? 1 : -1))
                Util.handlePlayButtonAction(player);
            return Futures.immediateFuture(new SessionResult(SessionResult.RESULT_SUCCESS));
        }

        // A headset play key when the app isn't running
        @Override
        public ListenableFuture<MediaItemsWithStartPosition> onPlaybackResumption(
            @SuppressWarnings("null") MediaSession session,
            @SuppressWarnings("null") MediaSession.ControllerInfo controller, boolean isForPlayback) {
            var music = Music.loadMusic(PlaybackService.this);
            if (music.isEmpty())
                return Futures.immediateFailedFuture(new IllegalStateException("No music to resume"));
            return Futures.immediateFuture(
                createPlaylist(music, settings.getPlayingMusicId(), settings.getPlayingMusicPosition()));
        }
    }
}

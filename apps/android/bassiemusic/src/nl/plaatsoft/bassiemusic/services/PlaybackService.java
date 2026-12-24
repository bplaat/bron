/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.HashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import java.util.stream.IntStream;

import android.app.PendingIntent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;
import androidx.core.content.ContextCompat;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.Timeline;
import androidx.media3.common.util.Util;
import androidx.media3.datasource.DataSpec;
import androidx.media3.datasource.DefaultDataSource;
import androidx.media3.datasource.ResolvingDataSource;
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
import nl.plaatsoft.bassiemusic.Session;
import nl.plaatsoft.bassiemusic.Settings;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;

import org.jspecify.annotations.Nullable;

/** Plays the music, also in the background with a media notification and headset keys */
public class PlaybackService extends MediaSessionService {
    /** Plays a queue of the library, so its tracks don't have to be sent to the service */
    public static final SessionCommand COMMAND_PLAY = new SessionCommand("play", Bundle.EMPTY);
    public static final String EXTRA_QUEUE_ID = "queue_id";
    public static final String EXTRA_INDEX = "index";
    public static final SessionCommand COMMAND_HISTORY_PREVIOUS = new SessionCommand("history_previous", Bundle.EMPTY);
    public static final SessionCommand COMMAND_HISTORY_NEXT = new SessionCommand("history_next", Bundle.EMPTY);

    private static final int PREVIOUS_RESET_TIMEOUT = 25000;
    private static final int SEEK_SKIP_TIME = 10000;
    private static final int MAX_FAILED_STREAMS = 3;

    private @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;
    private final Consumer<Library> libraryListener = this::onLibraryChanged;
    // The music that can't be opened, until the user plays something again
    private final Set<String> failedIds = new HashSet<>();
    private int failedStreams = 0;
    private @SuppressWarnings({"null", "NullAway.Init"}) LibraryService libraryService;
    private @SuppressWarnings({"null", "NullAway.Init"}) ExoPlayer exoPlayer;
    private @SuppressWarnings({"null", "NullAway.Init"}) HistoryPlayer player;
    private @SuppressWarnings({"null", "NullAway.Init"}) PlayCounter playCounter;
    private @SuppressWarnings({"null", "NullAway.Init"}) MediaSession session;

    @Override
    public void onCreate() {
        super.onCreate();
        settings = new Settings(this);
        libraryService = LibraryService.getInstance(this);

        // Leave the foreground directly when paused, so the notification can be swiped away
        setForegroundServiceTimeoutMs(0);

        var notificationProvider = new DefaultMediaNotificationProvider(this);
        notificationProvider.setSmallIcon(R.drawable.ic_music_note);
        setMediaNotificationProvider(notificationProvider);

        exoPlayer = createPlayer();
        player = new HistoryPlayer(exoPlayer, this::isPlayable);
        player.setRepeatMode(Player.REPEAT_MODE_ALL);
        player.setShuffleModeEnabled(settings.isShuffling());
        player.addListener(new PlayerListener());
        playCounter = new PlayCounter(player, (mediaItem, playedAt) -> {
            var track = getTrack(mediaItem);
            if (track != null && track.isOnServer())
                libraryService.addPlay(track.id(), playedAt);
        });
        player.addListener(playCounter);

        session =
            new MediaSession.Builder(this, player)
                .setCallback(new SessionCallback())
                .setBitmapLoader(
                    new CacheBitmapLoader(new Covers.Loader(this, MediaSession.getBitmapDimensionLimit(this))))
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
        libraryService.addListener(libraryListener);
    }

    // Only use the audio parts of ExoPlayer, so R8 removes the others
    private ExoPlayer createPlayer() {
        return new ExoPlayer
            .Builder(this,
                (handler, videoListener, audioListener, textOutput, metadataOutput)
                    -> new Renderer[] {
                        new MediaCodecAudioRenderer(this, MediaCodecSelector.DEFAULT, handler, audioListener)},
                new ProgressiveMediaSource.Factory(
                    new ResolvingDataSource.Factory(new DefaultDataSource.Factory(this), this::resolveTrack),
                    new DefaultExtractorsFactory().setConstantBitrateSeekingEnabled(true)))
            .setAudioAttributes(new AudioAttributes.Builder()
                                    .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                                    .setUsage(C.USAGE_MEDIA)
                                    .build(),
                true)
            .setHandleAudioBecomingNoisy(true)
            .setMaxSeekToPreviousPositionMs(PREVIOUS_RESET_TIMEOUT)
            .setSeekBackIncrementMs(SEEK_SKIP_TIME)
            .setSeekForwardIncrementMs(SEEK_SKIP_TIME)
            .build();
    }

    // Finds the file or stream of a track when it is opened, in the background
    private DataSpec resolveTrack(DataSpec dataSpec) throws IOException {
        var library = libraryService.getLibrary();
        var id = Track.getId(dataSpec.uri);
        var track = library != null && id != null ? library.getTrack(id) : null;
        if (track != null && track.fileUri() != null)
            return dataSpec.withUri(track.fileUri());
        var login = Session.getInstance(this).getLogin();
        if (library == null || track == null || login == null || !library.isPlayable(track))
            throw new FileNotFoundException("No file or stream for " + dataSpec.uri);
        var uri = Uri.parse(login.serverUrl() + "/api/tracks/" + track.id() + "/file");
        return dataSpec.buildUpon()
            .setUri(uri)
            .setHttpRequestHeaders(Session.getInstance(this).getHeaders(uri))
            .build();
    }

    @Override
    public MediaSession onGetSession(@SuppressWarnings("null") MediaSession.ControllerInfo controllerInfo) {
        return session;
    }

    @Override
    public void onDestroy() {
        libraryService.removeListener(libraryListener);
        rememberMusic();
        playCounter.release();
        session.release();
        player.release();
        super.onDestroy();
    }

    private void rememberMusic() {
        var track = getTrack(player.getCurrentMediaItem());
        if (track != null && settings.isRememberMusic()) {
            settings.setPlayingTrackId(track.id());
            settings.setPlayingTrackPosition(player.getCurrentPosition());
        }
    }

    // MARK: Library
    // The track can have another ID in the library since it was added to the queue
    private @Nullable Track getTrack(@Nullable MediaItem mediaItem) {
        var library = libraryService.getLibrary();
        return library != null && mediaItem != null ? library.getTrack(mediaItem.mediaId) : null;
    }

    private boolean isPlayable(MediaItem mediaItem) {
        return isPlayable(getTrack(mediaItem));
    }

    private boolean isPlayable(@Nullable Track track) {
        var library = libraryService.getLibrary();
        return library != null && track != null && !failedIds.contains(track.id()) && library.isPlayable(track)
            && (track.hasFile() || failedStreams < MAX_FAILED_STREAMS);
    }

    // The player only gets a queue from the library when it has none, so a changed library never replaces the queue. It
    // prepares the queue when it starts playing, so there is no media notification before that.
    private void onLibraryChanged(Library library) {
        // The music of the server is gone after logging out
        var mediaItem = player.getCurrentMediaItem();
        if (mediaItem != null && !library.hasAccount() && Track.isServerId(mediaItem.mediaId)
            && getTrack(mediaItem) == null) {
            player.stop();
            player.clearMediaItems();
        }
        updateWakeMode();
        if (player.getMediaItemCount() == 0 && !library.tracks().isEmpty()) {
            var queue = getLastQueue(library);
            player.setMediaItems(queue.mediaItems, queue.startIndex, queue.startPositionMs);
        }
    }

    // The queue of before the restart at its last position, or all tracks at a random one
    private MediaItemsWithStartPosition getLastQueue(Library library) {
        var queue = library.getQueue(settings.getPlayingQueueId(), settings.getPlayingTrackId());
        var index = queue.indexOf(settings.getPlayingTrackId());
        return index != -1
            ? new MediaItemsWithStartPosition(queue.toMediaItems(), index, settings.getPlayingTrackPosition())
            : new MediaItemsWithStartPosition(queue.toMediaItems(), queue.randomIndex(), 0);
    }

    // Keeps the network awake while streaming
    private void updateWakeMode() {
        var track = getTrack(player.getCurrentMediaItem());
        exoPlayer.setWakeMode(track == null || track.hasFile() ? C.WAKE_MODE_LOCAL : C.WAKE_MODE_NETWORK);
    }

    // Returns false when nothing in the queue can be played
    private boolean play(String queueId, int index) {
        var library = libraryService.getLibrary();
        var queue = library != null ? library.getQueue(queueId) : null;
        if (queue == null)
            return false;
        failedIds.clear();
        failedStreams = 0;
        var count = queue.tracks().size();
        var firstIndex = IntStream.range(0, count)
                             .map(i -> (index + i) % count)
                             .filter(i -> isPlayable(queue.tracks().get(i)))
                             .findFirst();
        if (!firstIndex.isPresent())
            return false;

        // Seeking in the same queue keeps its shuffle order and history
        if (isPlaying(queue))
            player.seekTo(firstIndex.getAsInt(), 0);
        else
            player.setMediaItems(queue.toMediaItems(), firstIndex.getAsInt(), 0);
        settings.setPlayingQueueId(queueId);
        Util.handlePlayButtonAction(player);
        return true;
    }

    private boolean isPlaying(Queue queue) {
        var timeline = player.getCurrentTimeline();
        var window = new Timeline.Window();
        return timeline.getWindowCount() == queue.tracks().size()
            && IntStream.range(0, timeline.getWindowCount())
                   .allMatch(i -> queue.tracks().get(i).equals(getTrack(timeline.getWindow(i, window).mediaItem)));
    }

    // MARK: Player listener
    private class PlayerListener implements Player.Listener {
        @Override
        public void onEvents(@SuppressWarnings("null") Player player, @SuppressWarnings("null") Player.Events events) {
            if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_POSITION_DISCONTINUITY,
                    Player.EVENT_IS_PLAYING_CHANGED))
                rememberMusic();
            if (events.contains(Player.EVENT_MEDIA_ITEM_TRANSITION))
                updateWakeMode();
        }

        @Override
        public void onShuffleModeEnabledChanged(boolean isShuffling) {
            settings.setShuffling(isShuffling);
        }

        @Override
        public void onPlaybackStateChanged(int playbackState) {
            var track = getTrack(player.getCurrentMediaItem());
            if (playbackState == Player.STATE_READY && track != null && !track.hasFile())
                failedStreams = 0;
        }

        // Skips music that can't be played. After a few streams the server is probably gone, then only files are left.
        @Override
        public void onPlayerError(@SuppressWarnings("null") PlaybackException exception) {
            Log.e(getPackageName(), "Can't play music", exception);
            var track = getTrack(player.getCurrentMediaItem());
            if (track != null && isPlayable(track)) {
                failedIds.add(track.id());
                if (!track.hasFile())
                    failedStreams++;
            }
            if (player.seekToPlayable(true))
                player.prepare();
        }
    }

    // MARK: Session callback
    private class SessionCallback implements MediaSession.Callback {
        @Override
        public MediaSession.ConnectionResult onConnect(@SuppressWarnings("null") MediaSession session,
            @SuppressWarnings("null") MediaSession.ControllerInfo controller) {
            // Nobody gets the queue, a library with a lot of tracks is too large to send to other processes
            var result =
                new MediaSession.ConnectionResult.AcceptedResultBuilder(session, controller)
                    .setAvailablePlayerCommands(MediaSession.ConnectionResult.DEFAULT_PLAYER_COMMANDS.buildUpon()
                            .remove(Player.COMMAND_GET_TIMELINE)
                            .build());
            // Only the app itself can use the custom commands
            if (controller.getPackageName().equals(getPackageName()))
                result.setAvailableSessionCommands(MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon()
                        .add(COMMAND_PLAY)
                        .add(COMMAND_HISTORY_PREVIOUS)
                        .add(COMMAND_HISTORY_NEXT)
                        .build());
            return result.build();
        }

        @Override
        public ListenableFuture<SessionResult> onCustomCommand(@SuppressWarnings("null") MediaSession session,
            @SuppressWarnings("null") MediaSession.ControllerInfo controller,
            @SuppressWarnings("null") SessionCommand command, @SuppressWarnings("null") Bundle args) {
            if (command.equals(COMMAND_PLAY)) {
                var isPlaying = play(Objects.requireNonNull(args.getString(EXTRA_QUEUE_ID)), args.getInt(EXTRA_INDEX));
                return Futures.immediateFuture(
                    new SessionResult(isPlaying ? SessionResult.RESULT_SUCCESS : SessionError.ERROR_IO));
            }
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
            return Futures.transform(libraryService.loadAsync(), library -> {
                if (library.tracks().isEmpty())
                    throw new IllegalStateException("No music to resume");
                return getLastQueue(library);
            }, ContextCompat.getMainExecutor(PlaybackService.this));
        }
    }
}

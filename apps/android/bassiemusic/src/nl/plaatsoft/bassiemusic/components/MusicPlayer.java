/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.Objects;

import android.content.Context;
import android.net.Uri;
import android.os.Bundle;
import android.util.AttributeSet;
import android.view.View;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.SeekBar;
import android.widget.TextSwitcher;
import android.widget.TextView;
import androidx.media3.common.C;
import androidx.media3.common.Player;
import androidx.media3.common.util.Util;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionCommand;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.Music;
import nl.plaatsoft.bassiemusic.services.PlaybackService;

import org.jspecify.annotations.Nullable;

/** The controls of the music that the playback service plays */
public class MusicPlayer extends LinearLayout {
    private static final int SYNC_TIMEOUT = 200;

    public static interface OnInfoClickListener {
        public void onInfoClick();
    }

    private final Runnable syncPositionInterval = this::syncPosition;
    private final ImageView infoCoverImage;
    private final TextSwitcher infoTitleLabel;
    private final TextSwitcher infoArtistsLabel;
    private final TextSwitcher infoDurationLabel;
    private final ImageButton playButton;
    private final TextSwitcher timeCurrentLabel;
    private final TextSwitcher timeUntilLabel;
    private final SeekBar seekBar;

    private @Nullable OnInfoClickListener onInfoClickListener;
    private @Nullable MediaController controller;
    private @Nullable Uri coverUri;

    @SuppressWarnings("this-escape")
    public MusicPlayer(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        inflate(context, R.layout.view_music_player, this);

        infoCoverImage = findViewById(R.id.music_player_info_cover_image);
        infoTitleLabel = findViewById(R.id.music_player_info_title_label);
        infoArtistsLabel = findViewById(R.id.music_player_info_artists_label);
        infoDurationLabel = findViewById(R.id.music_player_info_duration_label);
        playButton = findViewById(R.id.music_player_play_button);
        timeCurrentLabel = findViewById(R.id.music_player_time_current_label);
        timeUntilLabel = findViewById(R.id.music_player_time_until_label);
        seekBar = findViewById(R.id.music_player_seekbar);

        findViewById(R.id.music_player_info_button).setOnClickListener(v -> {
            if (onInfoClickListener != null)
                onInfoClickListener.onInfoClick();
        });
    }

    public void setOnInfoClickListener(OnInfoClickListener onInfoClickListener) {
        this.onInfoClickListener = onInfoClickListener;
    }

    public void setController(MediaController controller) {
        this.controller = controller;
        controller.addListener(new Player.Listener() {
            @Override
            public void onEvents(
                @SuppressWarnings("null") Player player, @SuppressWarnings("null") Player.Events events) {
                syncUserInterface();
            }
        });

        playButton.setOnClickListener(v -> Util.handlePlayPauseButtonAction(controller));
        setSeekAction(R.id.music_player_previous_button, controller, controller::seekToPrevious);
        setSeekAction(R.id.music_player_seek_back_button, controller, controller::seekBack);
        setSeekAction(R.id.music_player_seek_forward_button, controller, controller::seekForward);
        setSeekAction(R.id.music_player_next_button, controller, controller::seekToNext);
        setHistoryAction(R.id.music_player_previous_button, controller, PlaybackService.COMMAND_HISTORY_PREVIOUS);
        setHistoryAction(R.id.music_player_next_button, controller, PlaybackService.COMMAND_HISTORY_NEXT);

        seekBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onStartTrackingTouch(@SuppressWarnings("null") SeekBar seekBar) {}

            @Override
            public void onProgressChanged(@SuppressWarnings("null") SeekBar seekBar, int progress, boolean fromUser) {
                if (fromUser)
                    setTimeLabels(progress);
            }

            @Override
            public void onStopTrackingTouch(@SuppressWarnings("null") SeekBar seekBar) {
                controller.seekTo(seekBar.getProgress());
                Util.handlePlayButtonAction(controller);
            }
        });

        syncUserInterface();
    }

    // Seeking also resumes paused music
    private void setSeekAction(int buttonId, MediaController controller, Runnable seek) {
        findViewById(buttonId).setOnClickListener(v -> {
            seek.run();
            Util.handlePlayButtonAction(controller);
        });
    }

    private void setHistoryAction(int buttonId, MediaController controller, SessionCommand command) {
        findViewById(buttonId).setOnLongClickListener(v -> {
            var unused = controller.sendCustomCommand(command, Bundle.EMPTY);
            return true;
        });
    }

    public void release() {
        removeCallbacks(syncPositionInterval);
        controller = null;
    }

    @Override
    protected void onWindowVisibilityChanged(int visibility) {
        super.onWindowVisibilityChanged(visibility);
        syncPosition();
    }

    private void syncUserInterface() {
        if (controller == null || controller.getCurrentMediaItem() == null)
            return;

        var metadata = controller.getMediaMetadata();
        if (!Objects.equals(metadata.artworkUri, coverUri)) {
            coverUri = metadata.artworkUri;
            if (coverUri != null) {
                FetchImageTask.with(getContext())
                    .load(coverUri.toString())
                    .width(infoCoverImage.getLayoutParams().width)
                    .fadeIn()
                    .into(infoCoverImage)
                    .then(image -> {}, exception -> {})
                    .fetch();
            }
        }
        setInfoLabel(infoTitleLabel, metadata.title);
        setInfoLabel(infoArtistsLabel, metadata.artist);
        setInfoLabel(infoDurationLabel, Music.formatDuration(metadata.durationMs != null ? metadata.durationMs : 0));

        var showPlay = Util.shouldShowPlayButton(controller);
        playButton.setImageResource(showPlay ? R.drawable.ic_play : R.drawable.ic_pause);
        playButton.setContentDescription(
            getContext().getString(showPlay ? R.string.music_player_play_button : R.string.music_player_pause_button));
        seekBar.setMax((int)getDuration());
        syncPosition();
    }

    private static void setInfoLabel(TextSwitcher label, @Nullable CharSequence text) {
        var newText = text != null ? text.toString() : "";
        if (!((TextView)label.getCurrentView()).getText().toString().equals(newText))
            label.setText(newText);
        label.setSelected(true);
    }

    // The duration of the metadata is known before the music is prepared
    private long getDuration() {
        if (controller == null)
            return 0;
        if (controller.getDuration() != C.TIME_UNSET)
            return controller.getDuration();
        var duration = controller.getMediaMetadata().durationMs;
        return duration != null ? duration : 0;
    }

    private void setTimeLabels(long position) {
        timeCurrentLabel.setCurrentText(Music.formatDuration(position));
        timeUntilLabel.setCurrentText("-" + Music.formatDuration(Math.max(getDuration() - position, 0)));
    }

    private void syncPosition() {
        removeCallbacks(syncPositionInterval);
        if (controller == null || getWindowVisibility() != View.VISIBLE)
            return;

        // Don't move the seekbar while the user drags it
        if (!seekBar.isPressed()) {
            setTimeLabels(controller.getCurrentPosition());
            seekBar.setProgress((int)controller.getCurrentPosition(), true);
        }
        if (controller.isPlaying())
            postDelayed(syncPositionInterval, SYNC_TIMEOUT);
    }
}

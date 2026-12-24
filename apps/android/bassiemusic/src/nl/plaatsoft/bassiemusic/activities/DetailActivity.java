/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.activities;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.components.CoverAdapter;
import nl.plaatsoft.bassiemusic.components.CoverGridLayoutManager;
import nl.plaatsoft.bassiemusic.components.MusicPlayer;
import nl.plaatsoft.bassiemusic.components.TrackAdapter;
import nl.plaatsoft.bassiemusic.components.ViewsAdapter;
import nl.plaatsoft.bassiemusic.models.Library;
import nl.plaatsoft.bassiemusic.models.Queue;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.Covers;

import org.jspecify.annotations.Nullable;

/** A page of an album, artist or playlist, with a header that scrolls together with the lists below it */
public abstract class DetailActivity extends PlayerActivity {
    protected static final String EXTRA_ID = "id";

    protected @SuppressWarnings({"null", "NullAway.Init"}) String id;
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView list;
    private ConcatAdapter adapter = new ConcatAdapter();
    private List<TrackAdapter> trackAdapters = new ArrayList<>();
    private String title = "";
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton pinButton;

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_detail);
        id = Objects.requireNonNull(getIntent().getStringExtra(EXTRA_ID));

        var musicPlayer = (MusicPlayer)findViewById(R.id.detail_music_player);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), musicPlayer);
        connectMusicPlayer(musicPlayer);
        findViewById(R.id.detail_back_button).setOnClickListener(v -> finish());

        var layoutManager = new CoverGridLayoutManager(this);
        layoutManager.setSpanSizeLookup(() -> adapter);
        pinButton = findViewById(R.id.detail_pin_button);
        list = findViewById(R.id.detail_list);
        list.setLayoutManager(layoutManager);
        list.setItemAnimator(null);

        // The app bar takes over the title when the header is scrolled away
        var titleLabel = (TextView)findViewById(R.id.detail_title_label);
        list.addOnScrollListener(new RecyclerView.OnScrollListener() {
            @Override
            public void onScrolled(RecyclerView recyclerView, int dx, int dy) {
                titleLabel.setText(layoutManager.findFirstVisibleItemPosition() > 0 ? title : "");
            }
        });

        connectLibrary();
    }

    /** Shows the item of the page when it is changed, returns its music or null when the item is gone */
    protected abstract @Nullable Queue showItem(Library library);

    @Override
    protected void onLibraryChanged(Library library) {
        var queue = showItem(library);
        if (queue == null) {
            finish();
            return;
        }
        for (var trackAdapter : trackAdapters)
            trackAdapter.setLibrary(library);

        // Music that is only on the device is already offline
        var isPinned = library.isPinned(queue.id());
        var isComplete = queue.tracks().stream().allMatch(Track::hasFile);
        var isPinnable = library.hasAccount() && queue.tracks().stream().anyMatch(Track::isOnServer);
        pinButton.setVisibility(isPinned || isPinnable ? View.VISIBLE : View.GONE);
        if (isPinned)
            pinButton.setImageResource(isComplete ? R.drawable.ic_download_circle : R.drawable.ic_progress_download);
        else
            pinButton.setImageResource(R.drawable.ic_download);
        pinButton.setContentDescription(
            getString(isPinned ? R.string.offline_remove_button : R.string.offline_add_button));
        pinButton.setOnClickListener(v -> setPinned(queue, !isPinned));
    }

    /** Shows the like button of an item that is on the server */
    protected void showLikeButton(Library library, String itemType, String itemId) {
        var likeButton = (ImageButton)findViewById(R.id.detail_like_button);
        likeButton.setVisibility(Track.isServerId(itemId) ? View.VISIBLE : View.GONE);
        var isLiked = library.isLiked(itemId);
        MusicPlayer.setLikeButton(likeButton, isLiked);
        likeButton.setOnClickListener(v -> libraryService.setLiked(itemType, itemId, !isLiked));
    }

    @Override
    protected void onPlayingTrackChanged(String trackId) {
        for (var trackAdapter : trackAdapters)
            trackAdapter.setSelectedId(trackId);
    }

    @Override
    protected void onShuffleModeChanged(boolean isShuffling) {}

    @Override
    protected void onPlayerInfoClick() {
        var track = library != null ? library.getTrack(getPlayingTrackId()) : null;
        if (track != null && !track.album().id().equals(id))
            AlbumActivity.open(this, track.album().id());
    }

    /** Starts the page again with only the header, it stays where it is scrolled to when the lists are added again */
    protected View showHeader(Uri coverUri, String title, String info, Queue queue) {
        this.title = title;
        adapter = new ConcatAdapter();
        trackAdapters = new ArrayList<>();
        var layoutManager = Objects.requireNonNull(list.getLayoutManager());
        var scrollState = layoutManager.onSaveInstanceState();
        list.setAdapter(adapter);
        layoutManager.onRestoreInstanceState(scrollState);

        var header = getLayoutInflater().inflate(R.layout.item_detail_header, list, false);
        var coverImage = (ImageView)header.findViewById(R.id.detail_header_cover);
        Covers.load(coverUri, coverImage, coverImage.getLayoutParams().width);
        ((TextView)header.findViewById(R.id.detail_header_title)).setText(title);
        ((TextView)header.findViewById(R.id.detail_header_info))
            .setText(info + " - " + Track.formatDuration(Track.totalDuration(queue.tracks())));
        header.findViewById(R.id.detail_header_play_button).setOnClickListener(v -> playInOrder(queue));
        header.findViewById(R.id.detail_header_shuffle_button).setOnClickListener(v -> playShuffled(queue));
        adapter.addAdapter(new ViewsAdapter(List.of(header)));
        return header;
    }

    protected void addSubheader(String text) {
        var subheader = (TextView)getLayoutInflater().inflate(R.layout.item_subheader, list, false);
        subheader.setText(text);
        adapter.addAdapter(new ViewsAdapter(List.of(subheader)));
    }

    protected void addAdapter(CoverAdapter<?> coverAdapter) {
        adapter.addAdapter(coverAdapter);
    }

    protected void addTracks(TrackAdapter.Page page, List<Track> tracks, Queue queue) {
        // A playlist can have the same track more than once
        var trackAdapter = new TrackAdapter(page,
            (track, position)
                -> playTrack(queue, track, page == TrackAdapter.Page.PLAYLIST ? position : queue.indexOf(track.id())),
            this::onTrackMenuItem);
        trackAdapter.setTracks(tracks);
        trackAdapter.setSelectedId(getPlayingTrackId());
        trackAdapters.add(trackAdapter);
        adapter.addAdapter(trackAdapter);
    }

    protected String getTracksLabel(List<Track> tracks) {
        return getResources().getQuantityString(R.plurals.tracks_label, tracks.size(), tracks.size());
    }
}

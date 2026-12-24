/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.stream.Stream;

import android.app.AlertDialog;
import android.content.Context;
import android.text.InputFilter;
import android.view.LayoutInflater;
import android.view.WindowManager;
import android.widget.EditText;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.models.Playlist;
import nl.plaatsoft.bassiemusic.models.Track;
import nl.plaatsoft.bassiemusic.services.LibraryService;

/** The dialogs to change playlists */
public final class PlaylistDialogs {
    private PlaylistDialogs() {}

    /** Creates a playlist with tracks of the server */
    public static void showCreate(Context context, List<String> trackIds) {
        showName(context, R.string.playlist_create_title_label, "",
            name -> LibraryService.getInstance(context).savePlaylist(Playlist.create(name, trackIds)));
    }

    public static void showRename(Context context, Playlist playlist) {
        showName(context, R.string.playlist_rename_title_label, playlist.name(),
            name -> LibraryService.getInstance(context).savePlaylist(playlist.withName(name)));
    }

    private static void showName(Context context, int titleId, String name, Consumer<String> onName) {
        var view = LayoutInflater.from(context).inflate(R.layout.dialog_playlist_name, null);
        var nameInput = (EditText)view.findViewById(R.id.playlist_name_input);
        nameInput.setFilters(new InputFilter[] {new InputFilter.LengthFilter(Playlist.MAX_NAME_LENGTH)});
        nameInput.setText(name);
        nameInput.setSelection(nameInput.length());
        var dialog = new AlertDialog.Builder(context)
                         .setTitle(titleId)
                         .setView(view)
                         .setNegativeButton(R.string.dialog_cancel_button, null)
                         .setPositiveButton(R.string.dialog_save_button,
                             (dialogInterface, which) -> {
                                 var newName = nameInput.getText().toString().trim();
                                 if (!newName.isEmpty())
                                     onName.accept(newName);
                             })
                         .create();
        var window = dialog.getWindow();
        if (window != null)
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE);
        dialog.show();
        nameInput.requestFocus();
    }

    /** Adds a track to a playlist that the user chooses, or to a new one */
    public static void showAdd(Context context, List<Playlist> playlists, Track track) {
        var names = Stream
                        .concat(Stream.of(context.getString(R.string.playlist_create_button)),
                            playlists.stream().map(Playlist::name))
                        .toArray(String[] ::new);
        new AlertDialog.Builder(context)
            .setTitle(R.string.menu_track_add_to_playlist)
            .setItems(names,
                (dialog, which) -> {
                    if (which == 0) {
                        showCreate(context, List.of(track.id()));
                        return;
                    }
                    var playlist = playlists.get(which - 1);
                    if (playlist.trackIds().size() >= Playlist.MAX_TRACKS)
                        return;
                    var trackIds = new ArrayList<>(playlist.trackIds());
                    trackIds.add(track.id());
                    LibraryService.getInstance(context).savePlaylist(playlist.withTrackIds(trackIds));
                })
            .setNegativeButton(R.string.dialog_cancel_button, null)
            .show();
    }

    public static void showDelete(Context context, Playlist playlist) {
        new AlertDialog.Builder(context)
            .setTitle(R.string.playlist_delete_button)
            .setMessage(context.getString(R.string.playlist_delete_message, playlist.name()))
            .setNegativeButton(R.string.dialog_cancel_button, null)
            .setPositiveButton(R.string.dialog_delete_button,
                (dialog, which) -> LibraryService.getInstance(context).deletePlaylist(playlist))
            .show();
    }
}

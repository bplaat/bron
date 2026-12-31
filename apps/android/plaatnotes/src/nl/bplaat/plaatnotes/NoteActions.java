/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.util.function.Consumer;

import android.content.Context;
import android.content.Intent;
import android.view.Menu;

import nl.bplaat.plaatnotes.models.Note;
import nl.plaatsoft.android.fetch.FetchDataTask;

import org.json.JSONException;
import org.jspecify.annotations.Nullable;

// The actions on a note, the same in the list and the editor
public class NoteActions {
    private NoteActions() {}

    // Show the menu items that fit the note
    public static void prepareMenu(Menu menu, Note note) {
        menu.findItem(R.id.menu_note_pin).setVisible(!note.isTrashed && !note.isPinned);
        menu.findItem(R.id.menu_note_unpin).setVisible(!note.isTrashed && note.isPinned);
        menu.findItem(R.id.menu_note_color).setVisible(!note.isTrashed);
        menu.findItem(R.id.menu_note_archive).setVisible(!note.isTrashed && !note.isArchived);
        menu.findItem(R.id.menu_note_unarchive).setVisible(!note.isTrashed && note.isArchived);
        menu.findItem(R.id.menu_note_share).setVisible(!note.isTrashed);
        menu.findItem(R.id.menu_note_trash).setVisible(!note.isTrashed);
        menu.findItem(R.id.menu_note_restore).setVisible(note.isTrashed);
        menu.findItem(R.id.menu_note_delete).setVisible(note.isTrashed);
    }

    // The note after a menu action, null for the actions that don't change it
    public static @Nullable Note apply(Note note, int itemId) {
        var changed = note.copy();
        if (itemId == R.id.menu_note_pin || itemId == R.id.menu_note_unpin) {
            // A pinned note is never archived, like in Google Keep
            changed.isPinned = itemId == R.id.menu_note_pin;
            if (changed.isPinned)
                changed.isArchived = false;
        } else if (itemId == R.id.menu_note_archive || itemId == R.id.menu_note_unarchive) {
            changed.isArchived = itemId == R.id.menu_note_archive;
            if (changed.isArchived)
                changed.isPinned = false;
        } else if (itemId == R.id.menu_note_trash || itemId == R.id.menu_note_restore) {
            changed.isTrashed = itemId == R.id.menu_note_trash;
        } else {
            return null;
        }
        return changed;
    }

    // The message of a change that moves the note out of sight, which can be undone
    public static int getMovedMessage(Note from, Note to) {
        if (to.isTrashed != from.isTrashed)
            return to.isTrashed ? R.string.note_trashed_message : R.string.note_restored_message;
        if (to.isArchived != from.isArchived)
            return to.isArchived ? R.string.note_archived_message : R.string.note_unarchived_message;
        return 0;
    }

    public static void share(Context context, Note note) {
        var intent = new Intent(Intent.ACTION_SEND);
        intent.setType("text/plain");
        if (note.title != null)
            intent.putExtra(Intent.EXTRA_SUBJECT, note.title);
        intent.putExtra(Intent.EXTRA_TEXT, note.title != null ? note.title + "\n\n" + note.body : note.body);
        context.startActivity(Intent.createChooser(intent, null));
    }

    public static void save(Context context, Note note, Consumer<Note> onSaved, FetchDataTask.OnErrorListener onError) {
        try {
            Api.get(context)
                .request("PUT", "notes/" + note.id, note.toUpdateJSON())
                .then(
                    data
                    -> {
                        try {
                            onSaved.accept(Note.fromJSON(Api.parse(data)));
                        } catch (JSONException exception) {
                            onError.onError(exception);
                        }
                    },
                    onError)
                .fetch();
        } catch (JSONException exception) {
            onError.onError(exception);
        }
    }

    public static void create(
        Context context, Note note, Consumer<Note> onSaved, FetchDataTask.OnErrorListener onError) {
        try {
            var body = note.toUpdateJSON();
            body.remove("isArchived");
            body.remove("isTrashed");
            var api = Api.get(context);
            api.request("POST", "users/" + api.getUserId() + "/notes", body)
                .then(
                    data
                    -> {
                        try {
                            onSaved.accept(Note.fromJSON(Api.parse(data)));
                        } catch (JSONException exception) {
                            onError.onError(exception);
                        }
                    },
                    onError)
                .fetch();
        } catch (JSONException exception) {
            onError.onError(exception);
        }
    }

    public static void delete(Context context, Note note, Runnable onDeleted, FetchDataTask.OnErrorListener onError) {
        Api.get(context).request("DELETE", "notes/" + note.id, null).then(data -> onDeleted.run(), onError).fetch();
    }
}

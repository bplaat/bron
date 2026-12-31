/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.time.Instant;

import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextWatcher;
import android.text.format.DateUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.PopupMenu;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.OnBackPressedCallback;

import nl.bplaat.plaatnotes.Checklist;
import nl.bplaat.plaatnotes.NoteActions;
import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.Store;
import nl.bplaat.plaatnotes.Sync;
import nl.bplaat.plaatnotes.components.NoteColors;
import nl.bplaat.plaatnotes.models.Note;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;

import org.json.JSONException;
import org.jspecify.annotations.Nullable;

// Edit a note, changes are saved while typing and when the editor closes
public class NoteActivity extends BaseActivity {
    // The id of the note to edit, without it a new note is created
    public static final String EXTRA_NOTE_ID = "note_id";
    // The result of a note that moved to the archive or trash: the note as JSON before and after the move
    public static final String EXTRA_FROM = "from";
    public static final String EXTRA_TO = "to";

    private static final int SAVE_DELAY = 1000;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable saveRunnable = this::save;

    private @SuppressWarnings({"null", "NullAway.Init"}) Store store;
    private @SuppressWarnings({"null", "NullAway.Init"}) View appBar;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText titleInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText bodyInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton pinButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView editedLabel;

    // The note as it's edited and as it's saved, a new note is saved once it has a text
    private Note note = new Note();
    private Note savedNote = new Note();
    private boolean continuingList = false;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_note);
        store = Store.get(this);
        appBar = findViewById(R.id.note_app_bar);
        titleInput = findViewById(R.id.note_title_input);
        bodyInput = findViewById(R.id.note_body_input);
        pinButton = findViewById(R.id.note_pin_button);
        editedLabel = findViewById(R.id.note_edited_label);
        // The footer stays above the navigation bar and keyboard
        EdgeToEdgeUtils.applyWindowInsets(getWindow());

        // The note to edit, a text shared with the app or a new note
        var noteId = getIntent().getStringExtra(EXTRA_NOTE_ID);
        if (noteId != null) {
            var stored = store.findNote(noteId);
            if (stored == null) {
                finish();
                return;
            }
            note = stored.copy();
        } else if (Intent.ACTION_SEND.equals(getIntent().getAction())) {
            note.title = getIntent().getStringExtra(Intent.EXTRA_SUBJECT);
            var text = getIntent().getCharSequenceExtra(Intent.EXTRA_TEXT);
            note.body = text != null ? text.toString() : "";
        }
        savedNote = note.copy();
        titleInput.setText(note.title);
        bodyInput.setText(note.body);
        if (isNew() && note.body.isEmpty())
            bodyInput.requestFocus();

        titleInput.addTextChangedListener(createWatcher(false));
        bodyInput.addTextChangedListener(createWatcher(true));

        findViewById(R.id.note_back_button).setOnClickListener(view -> close());
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                close();
            }
        });
        pinButton.setOnClickListener(view -> applyAction(note.isPinned ? R.id.menu_note_unpin : R.id.menu_note_pin));
        findViewById(R.id.note_archive_button)
            .setOnClickListener(
                view -> applyAction(note.isArchived ? R.id.menu_note_unarchive : R.id.menu_note_archive));
        findViewById(R.id.note_restore_button).setOnClickListener(view -> applyAction(R.id.menu_note_restore));
        findViewById(R.id.note_color_button)
            .setOnClickListener(view -> NoteColors.showPicker(this, note.color, color -> {
                note.color = color;
                updateNote();
                onEdit();
            }));
        findViewById(R.id.note_checklist_button).setOnClickListener(view -> toggleChecklistLine());
        findViewById(R.id.note_menu_button).setOnClickListener(view -> {
            var menu = new PopupMenu(this, view, Gravity.END);
            menu.getMenuInflater().inflate(R.menu.note, menu.getMenu());
            NoteActions.prepareMenu(menu.getMenu(), note);
            // The editor has buttons for these
            for (var id : new int[] {R.id.menu_note_pin, R.id.menu_note_unpin, R.id.menu_note_color,
                     R.id.menu_note_archive, R.id.menu_note_unarchive, R.id.menu_note_restore})
                menu.getMenu().findItem(id).setVisible(false);
            menu.setOnMenuItemClickListener(item -> {
                if (item.getItemId() == R.id.menu_note_share) {
                    readInputs();
                    NoteActions.share(this, note);
                } else if (item.getItemId() == R.id.menu_note_delete) {
                    deleteForever();
                } else {
                    applyAction(item.getItemId());
                }
                return true;
            });
            menu.show();
        });
        updateNote();
    }

    @Override
    protected void onPause() {
        super.onPause();
        handler.removeCallbacks(saveRunnable);
        save();
    }

    private void readInputs() {
        var title = titleInput.getText().toString().trim();
        note.title = title.isEmpty() ? null : title;
        note.body = bodyInput.getText().toString();
    }

    // Saves after a change, the body also continues checklists
    private TextWatcher createWatcher(boolean continuesLists) {
        return new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {
                if (continuesLists && count == 1 && before == 0 && text.charAt(start) == '\n')
                    handler.post(() -> continueList(start));
            }

            @Override
            public void afterTextChanged(Editable text) {
                onEdit();
            }
        };
    }

    private void onEdit() {
        handler.removeCallbacks(saveRunnable);
        handler.postDelayed(saveRunnable, SAVE_DELAY);
    }

    // Show the color, buttons and edited time of the note
    private void updateNote() {
        var color = NoteColors.getColor(this, note.color);
        getWindow().getDecorView().setBackgroundColor(color);
        appBar.setBackgroundColor(color);
        pinButton.setImageResource(note.isPinned ? R.drawable.ic_pin : R.drawable.ic_pin_outline);
        pinButton.setContentDescription(
            getString(note.isPinned ? R.string.note_unpin_button : R.string.note_pin_button));
        var archiveButton = (ImageButton)findViewById(R.id.note_archive_button);
        archiveButton.setImageResource(note.isArchived ? R.drawable.ic_unarchive : R.drawable.ic_archive);
        archiveButton.setContentDescription(
            getString(note.isArchived ? R.string.note_unarchive_button : R.string.note_archive_button));

        // A note in the trash can only be restored or deleted
        pinButton.setVisibility(note.isTrashed ? View.GONE : View.VISIBLE);
        archiveButton.setVisibility(note.isTrashed ? View.GONE : View.VISIBLE);
        findViewById(R.id.note_restore_button).setVisibility(note.isTrashed ? View.VISIBLE : View.GONE);
        findViewById(R.id.note_color_button).setVisibility(note.isTrashed ? View.GONE : View.VISIBLE);
        findViewById(R.id.note_checklist_button).setVisibility(note.isTrashed ? View.GONE : View.VISIBLE);
        for (var input : new EditText[] {titleInput, bodyInput}) {
            input.setFocusable(!note.isTrashed);
            input.setFocusableInTouchMode(!note.isTrashed);
        }
        editedLabel.setText(isNew()
                ? ""
                : getString(R.string.note_edited_label,
                      DateUtils.getRelativeTimeSpanString(
                          Instant.parse(note.updatedAt).toEpochMilli(), System.currentTimeMillis(), 0)));
    }

    private boolean isNew() {
        return store.findNote(note.id) == null;
    }

    // Save the note when it changed, a new note only once it has a text
    private void save() {
        if (note.isTrashed && savedNote.isTrashed)
            return;
        readInputs();
        if (note.body.isBlank() || (!isNew() && note.hasSameContent(savedNote)))
            return;
        store.saveNote(note);
        savedNote = note.copy();
        updateNote();
        Sync.run(this, null);
    }

    // Pin, archive, trash or restore, a note that leaves the open section closes the editor with an undo
    private void applyAction(int itemId) {
        readInputs();
        var changed = NoteActions.apply(note, itemId);
        if (changed == null)
            return;
        if (changed.isArchived != note.isArchived || changed.isTrashed != note.isTrashed) {
            var from = note.copy();
            note = changed;
            if (isNew() && note.body.isBlank()) {
                finish();
                return;
            }
            save();
            try {
                setResult(RESULT_OK,
                    new Intent()
                        .putExtra(EXTRA_FROM, from.toJSON().toString())
                        .putExtra(EXTRA_TO, note.toJSON().toString()));
            } catch (JSONException exception) {
                // Then the move can't be undone
            }
            finish();
            return;
        }
        note = changed;
        updateNote();
        onEdit();
    }

    private void close() {
        readInputs();
        if (isNew() && note.body.isBlank() && note.title != null)
            Toast.makeText(this, R.string.note_empty_message, Toast.LENGTH_SHORT).show();
        finish();
    }

    private void deleteForever() {
        new AlertDialog.Builder(this)
            .setTitle(R.string.note_delete_button)
            .setMessage(R.string.note_delete_alert_message_label)
            .setPositiveButton(R.string.note_delete_button,
                (dialog, which) -> {
                    store.deleteNote(note);
                    Sync.run(this, null);
                    finish();
                })
            .setNegativeButton(R.string.cancel_button, null)
            .show();
    }

    // Enter on a checklist item starts the next item, on an empty item it ends the list
    private void continueList(int newlineIndex) {
        if (continuingList)
            return;
        var text = bodyInput.getText();
        if (newlineIndex >= text.length() || text.charAt(newlineIndex) != '\n')
            return;
        var lineStart = text.toString().lastIndexOf('\n', newlineIndex - 1) + 1;
        var next = Checklist.continueLine(text.subSequence(lineStart, newlineIndex).toString());
        if (next == null)
            return;
        continuingList = true;
        if (next.isEmpty()) {
            text.delete(lineStart, newlineIndex + 1);
        } else {
            text.insert(newlineIndex + 1, next);
            bodyInput.setSelection(newlineIndex + 1 + next.length());
        }
        continuingList = false;
    }

    // Make the line with the cursor a checklist item, or a normal line again
    private void toggleChecklistLine() {
        var text = bodyInput.getText();
        var cursor = Math.max(bodyInput.getSelectionStart(), 0);
        var lineStart = text.toString().lastIndexOf('\n', cursor - 1) + 1;
        var lineEnd = text.toString().indexOf('\n', cursor);
        var line = text.subSequence(lineStart, lineEnd == -1 ? text.length() : lineEnd).toString();
        var item = Checklist.parse(line);
        if (item != null) {
            text.replace(lineStart, lineStart + line.length() - item.text().length(), "");
        } else {
            text.insert(lineStart, "- [ ] ");
        }
        bodyInput.requestFocus();
    }
}

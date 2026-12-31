/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.time.Instant;
import java.util.function.Consumer;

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
import nl.bplaat.plaatnotes.components.NoteColors;
import nl.bplaat.plaatnotes.models.Note;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

// Edit a note, changes are saved while typing and when the editor closes
public class NoteActivity extends BaseActivity {
    // The note to edit as JSON, without it a new note is created
    public static final String EXTRA_NOTE = "note";
    // The result of a note that moved to the archive or trash: the note before the move
    public static final String EXTRA_FROM = "from";

    private static final int SAVE_DELAY = 1000;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable saveRunnable = this::save;

    private @SuppressWarnings({"null", "NullAway.Init"}) View root;
    private @SuppressWarnings({"null", "NullAway.Init"}) View appBar;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText titleInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText bodyInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton pinButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView editedLabel;

    // The note as it's edited and as it's saved on the server, the id is empty until a new note is created
    private Note note = new Note();
    private Note savedNote = new Note();
    private boolean saving = false;
    private boolean saveAgain = false;
    private boolean continuingList = false;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_note);
        root = findViewById(R.id.note_root);
        appBar = findViewById(R.id.note_app_bar);
        titleInput = findViewById(R.id.note_title_input);
        bodyInput = findViewById(R.id.note_body_input);
        pinButton = findViewById(R.id.note_pin_button);
        editedLabel = findViewById(R.id.note_edited_label);
        // The footer stays above the navigation bar and keyboard
        EdgeToEdgeUtils.applyWindowInsets(getWindow());

        // The note to edit, a text shared with the app or a new note
        var noteJson = getIntent().getStringExtra(EXTRA_NOTE);
        if (noteJson != null) {
            try {
                note = Note.fromJSON(new JSONObject(noteJson));
            } catch (JSONException exception) {
                finish();
                return;
            }
        } else if (Intent.ACTION_SEND.equals(getIntent().getAction())) {
            note.title = getIntent().getStringExtra(Intent.EXTRA_SUBJECT);
            var text = getIntent().getCharSequenceExtra(Intent.EXTRA_TEXT);
            note.body = text != null ? text.toString() : "";
        }
        savedNote = note.copy();
        titleInput.setText(note.title);
        bodyInput.setText(note.body);
        if (note.id.isEmpty() && note.body.isEmpty())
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
        editedLabel.setText(note.updatedAt.isEmpty()
                ? ""
                : getString(R.string.note_edited_label,
                      DateUtils.getRelativeTimeSpanString(
                          Instant.parse(note.updatedAt).toEpochMilli(), System.currentTimeMillis(), 0)));
    }

    // Save the note when it changed, a new note only once it has a text
    private void save() {
        if (note.isTrashed && savedNote.isTrashed)
            return;
        readInputs();
        if (note.equals(savedNote) || note.body.isBlank())
            return;
        if (saving) {
            saveAgain = true;
            return;
        }
        saving = true;
        var sent = note.copy();
        Consumer<Note> onSaved = saved -> {
            saving = false;
            savedNote = sent;
            note.id = saved.id;
            note.updatedAt = saved.updatedAt;
            savedNote.id = saved.id;
            updateNote();
            if (saveAgain) {
                saveAgain = false;
                save();
            }
        };
        if (note.id.isEmpty()) {
            NoteActions.create(this, sent, onSaved, this::onSaveError);
        } else {
            NoteActions.save(this, sent, onSaved, this::onSaveError);
        }
    }

    private void onSaveError(Exception exception) {
        saving = false;
        saveAgain = false;
        showError(root, exception, R.string.note_save_error_message);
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
            if (note.id.isEmpty() && note.body.isBlank()) {
                finish();
                return;
            }
            save();
            try {
                setResult(RESULT_OK,
                    new Intent()
                        .putExtra(EXTRA_FROM, from.toJSON().toString())
                        .putExtra(EXTRA_NOTE, note.toJSON().toString()));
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
        if (note.id.isEmpty() && note.body.isBlank() && note.title != null)
            Toast.makeText(this, R.string.note_empty_message, Toast.LENGTH_SHORT).show();
        finish();
    }

    private void deleteForever() {
        new AlertDialog.Builder(this)
            .setTitle(R.string.note_delete_button)
            .setMessage(R.string.note_delete_alert_message_label)
            .setPositiveButton(R.string.note_delete_button,
                (dialog, which)
                    -> NoteActions.delete(this, note, this::finish,
                        exception -> showError(root, exception, R.string.note_save_error_message)))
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

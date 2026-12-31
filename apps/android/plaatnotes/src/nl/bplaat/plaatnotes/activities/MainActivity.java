/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.util.ArrayList;
import java.util.List;

import android.Manifest;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.recyclerview.widget.RecyclerView;
import androidx.recyclerview.widget.StaggeredGridLayoutManager;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.bplaat.plaatnotes.Checklist;
import nl.bplaat.plaatnotes.NoteActions;
import nl.bplaat.plaatnotes.Push;
import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.Store;
import nl.bplaat.plaatnotes.Sync;
import nl.bplaat.plaatnotes.components.NoteColors;
import nl.bplaat.plaatnotes.components.NotesAdapter;
import nl.bplaat.plaatnotes.models.Note;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements NotesAdapter.Listener {
    private static final int SECTION_NOTES = 0;
    private static final int SECTION_ARCHIVE = 1;
    private static final int SECTION_TRASH = 2;
    private static final int[] SECTION_NAMES = {
        R.string.main_notes_chip, R.string.main_archive_chip, R.string.main_trash_chip};
    private static final int COLUMN_MIN_WIDTH = 180;
    private static final int SEARCH_DELAY = 300;

    private final ActivityResultLauncher<Intent> noteLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), this::onNoteClosed);
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final ActivityResultLauncher<String> notificationsLauncher =
        registerForActivityResult(new ActivityResultContracts.RequestPermission(), granted -> {});
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable search = this::loadNotes;
    private final Runnable onStoreChange = this::loadNotes;

    private @SuppressWarnings({"null", "NullAway.Init"}) Store store;
    private @SuppressWarnings({"null", "NullAway.Init"}) SwipeRefreshLayout swipeRefresh;
    private @SuppressWarnings({"null", "NullAway.Init"}) View dropButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView notesList;
    private @SuppressWarnings({"null", "NullAway.Init"}) StaggeredGridLayoutManager layoutManager;
    private @SuppressWarnings({"null", "NullAway.Init"}) NotesAdapter notesAdapter;
    private @SuppressWarnings({"null", "NullAway.Init"}) View addButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView title;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText searchInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton searchButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton viewButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout sectionsList;
    private @SuppressWarnings({"null", "NullAway.Init"}) View emptyPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView emptyTitle;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView emptyDescription;
    private @SuppressWarnings({"null", "NullAway.Init"}) OnBackPressedCallback closeSearchCallback;

    private int section = SECTION_NOTES;
    // The notes of the section, the pinned notes first
    private List<Note> notes = new ArrayList<>();
    private int oldLanguage = -1;
    private int oldTheme = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        store = Store.get(this);
        notesList = findViewById(R.id.main_notes_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), notesList);

        // Search
        title = findViewById(R.id.main_title);
        searchInput = findViewById(R.id.main_search_input);
        searchButton = findViewById(R.id.main_search_button);
        searchButton.setOnClickListener(view -> setSearchOpen(searchInput.getVisibility() != View.VISIBLE));
        searchInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                handler.removeCallbacks(search);
                handler.postDelayed(search, SEARCH_DELAY);
            }
        });
        closeSearchCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                setSearchOpen(false);
            }
        };
        getOnBackPressedDispatcher().addCallback(this, closeSearchCallback);

        // Grid or list view
        viewButton = findViewById(R.id.main_view_button);
        viewButton.setOnClickListener(view -> {
            settings.setListView(!settings.isListView());
            updateColumns();
        });

        // Drop needs the server
        dropButton = findViewById(R.id.main_drop_button);
        dropButton.setOnClickListener(view -> startActivity(new Intent(this, DropActivity.class)));

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.getMenu()
                .findItem(R.id.menu_options_empty_trash)
                .setVisible(section == SECTION_TRASH && !notes.isEmpty());
            optionsMenu.setOnMenuItemClickListener(item -> {
                if (item.getItemId() == R.id.menu_options_empty_trash) {
                    emptyTrash();
                    return true;
                }
                if (item.getItemId() == R.id.menu_options_settings) {
                    oldLanguage = settings.getLanguage();
                    oldTheme = settings.getTheme();
                    settingsLauncher.launch(new Intent(this, SettingsActivity.class));
                    return true;
                }
                return false;
            });
            optionsMenu.show();
        });

        // Sections
        sectionsList = findViewById(R.id.main_sections);
        updateSections();

        // Pull to sync
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnRefreshListener(this::sync);

        // Add button above the navigation bar
        addButton = findViewById(R.id.main_add_button);
        var addButtonMargin = ((ViewGroup.MarginLayoutParams)addButton.getLayoutParams()).bottomMargin;
        ViewCompat.setOnApplyWindowInsetsListener(addButton, (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars());
            ((ViewGroup.MarginLayoutParams)view.getLayoutParams()).bottomMargin = addButtonMargin + insets.bottom;
            view.requestLayout();
            return windowInsets;
        });
        addButton.setOnClickListener(view -> noteLauncher.launch(new Intent(this, NoteActivity.class)));

        // Notes
        emptyPage = findViewById(R.id.main_empty_page);
        emptyTitle = findViewById(R.id.main_empty_title);
        emptyDescription = findViewById(R.id.main_empty_description);
        notesAdapter = new NotesAdapter(this);
        layoutManager = new StaggeredGridLayoutManager(2, StaggeredGridLayoutManager.VERTICAL);
        notesList.setLayoutManager(layoutManager);
        notesList.setItemAnimator(null);
        notesList.setAdapter(notesAdapter);
        updateColumns();

        if (api.isLoggedIn()) {
            askNotifications();
            openDropFromPush(getIntent());
        }
        // Show update alert
        UpdateAlert.checkAndShow(this, addButton,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/plaatnotes/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/plaatnotes-android/v%s");
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        openDropFromPush(intent);
    }

    @Override
    public void onResume() {
        super.onResume();
        store.addListener(onStoreChange);
        var loggedIn = api.isLoggedIn();
        swipeRefresh.setEnabled(loggedIn);
        dropButton.setVisibility(loggedIn ? View.VISIBLE : View.GONE);
        loadNotes();
        if (loggedIn) {
            Push.register(this);
            Sync.run(this, null);
        }
    }

    @Override
    public void onPause() {
        super.onPause();
        store.removeListener(onStoreChange);
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        updateColumns();
    }

    // A tapped push notification of a drop opens the app with the data of the message
    private void openDropFromPush(Intent intent) {
        if (intent.getStringExtra("dropId") != null) {
            intent.removeExtra("dropId");
            startActivity(new Intent(this, DropActivity.class));
        }
    }

    // Drop shows a notification when a file is received
    private void askNotifications() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && Push.isAvailable(this)
            && !settings.isNotificationsAsked()
            && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            settings.setNotificationsAsked();
            notificationsLauncher.launch(Manifest.permission.POST_NOTIFICATIONS);
        }
    }

    private void onSettingsClosed() {
        // The activity can be recreated while the settings are open
        if (oldTheme == -1)
            return;
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        if (languageChanged || oldTheme != settings.getTheme())
            handler.post(() -> recreate());
        oldLanguage = oldTheme = -1;
    }

    // The editor moved the note to the archive or trash, which can be undone here
    private void onNoteClosed(ActivityResult result) {
        var data = result.getData();
        if (result.getResultCode() != RESULT_OK || data == null)
            return;
        try {
            var from = Note.fromJSON(new JSONObject(data.getStringExtra(NoteActivity.EXTRA_FROM)));
            var to = Note.fromJSON(new JSONObject(data.getStringExtra(NoteActivity.EXTRA_TO)));
            showUndo(from, to);
        } catch (JSONException | NullPointerException exception) {
            // The note isn't moved
        }
    }

    private void updateSections() {
        sectionsList.removeAllViews();
        for (var i = 0; i < SECTION_NAMES.length; i++) {
            var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, sectionsList, false);
            chip.setText(SECTION_NAMES[i]);
            // A selected filter chip shows a check mark with less padding before it
            if (i == section) {
                chip.setSelected(true);
                chip.setCompoundDrawablesRelativeWithIntrinsicBounds(R.drawable.ic_chip_check, 0, 0, 0);
                chip.setPaddingRelative(dp(this, 8), 0, chip.getPaddingEnd(), 0);
            }
            var chipSection = i;
            chip.setOnClickListener(view -> {
                if (section == chipSection)
                    return;
                section = chipSection;
                updateSections();
                addButton.setVisibility(section == SECTION_TRASH ? View.GONE : View.VISIBLE);
                loadNotes();
            });
            sectionsList.addView(chip);
        }
    }

    private void updateColumns() {
        var listView = settings.isListView();
        var width = getResources().getConfiguration().screenWidthDp;
        layoutManager.setSpanCount(listView ? 1 : Math.max(2, width / COLUMN_MIN_WIDTH));
        viewButton.setImageResource(listView ? R.drawable.ic_view_grid : R.drawable.ic_view_agenda);
        viewButton.setContentDescription(
            getString(listView ? R.string.main_grid_view_button : R.string.main_list_view_button));
    }

    private void setSearchOpen(boolean open) {
        title.setVisibility(open ? View.GONE : View.VISIBLE);
        searchInput.setVisibility(open ? View.VISIBLE : View.GONE);
        searchButton.setImageResource(open ? R.drawable.ic_close : R.drawable.ic_magnify);
        searchButton.setContentDescription(
            getString(open ? R.string.main_search_clear_button : R.string.main_search_button));
        closeSearchCallback.setEnabled(open);
        var inputMethodManager = getSystemService(InputMethodManager.class);
        if (open) {
            searchInput.requestFocus();
            inputMethodManager.showSoftInput(searchInput, 0);
        } else {
            searchInput.setText("");
            inputMethodManager.hideSoftInputFromWindow(searchInput.getWindowToken(), 0);
        }
    }

    private String getQuery() {
        return searchInput.getText().toString().trim();
    }

    // The notes of the section that match the search, the notes section has the pinned notes first
    private void loadNotes() {
        var query = getQuery();
        var sectionNotes = store.getNotes()
                               .stream()
                               .filter(note -> isInSection(note) && (query.isEmpty() || note.matches(query)))
                               .toList();
        notes =
            new ArrayList<>(sectionNotes.stream().filter(note -> note.isPinned && section == SECTION_NOTES).toList());
        notes.addAll(sectionNotes.stream().filter(note -> !note.isPinned || section != SECTION_NOTES).toList());
        showNotes();
    }

    private void sync() {
        Sync.run(this, errorMessage -> {
            swipeRefresh.setRefreshing(false);
            if (errorMessage != null)
                Snackbar.make(swipeRefresh, errorMessage, Snackbar.LENGTH_LONG).show();
        });
    }

    private void showNotes() {
        var items = new ArrayList<Object>();
        var pinned = notes.stream().filter(note -> note.isPinned && section == SECTION_NOTES).toList();
        var others = notes.stream().filter(note -> !note.isPinned || section != SECTION_NOTES).toList();
        if (!pinned.isEmpty()) {
            items.add(getString(R.string.main_pinned_header));
            items.addAll(pinned);
            if (!others.isEmpty())
                items.add(getString(R.string.main_others_header));
        }
        if (section == SECTION_TRASH && !others.isEmpty())
            items.add(getString(R.string.main_trash_header));
        items.addAll(others);
        notesAdapter.setItems(items);

        var isSearch = !getQuery().isEmpty();
        emptyPage.setVisibility(notes.isEmpty() ? View.VISIBLE : View.GONE);
        emptyTitle.setText(isSearch          ? R.string.main_empty_search_title_label
                : section == SECTION_ARCHIVE ? R.string.main_empty_archive_title_label
                : section == SECTION_TRASH   ? R.string.main_empty_trash_title_label
                                             : R.string.main_empty_title_label);
        emptyDescription.setText(isSearch    ? R.string.main_empty_search_description_label
                : section == SECTION_ARCHIVE ? R.string.main_empty_archive_description_label
                : section == SECTION_TRASH   ? R.string.main_empty_trash_description_label
                                             : R.string.main_empty_description_label);
    }

    private boolean isInSection(Note note) {
        if (section == SECTION_TRASH)
            return note.isTrashed;
        if (section == SECTION_ARCHIVE)
            return note.isArchived && !note.isTrashed;
        return !note.isArchived && !note.isTrashed;
    }

    // Save a change on this device and sync it
    private void change(Note from, Note to, boolean withUndo) {
        store.saveNote(to);
        Sync.run(this, null);
        if (withUndo)
            showUndo(from, to);
    }

    private void showUndo(Note from, Note to) {
        var message = NoteActions.getMovedMessage(from, to);
        if (message == 0)
            return;
        Snackbar.make(swipeRefresh, message, Snackbar.LENGTH_LONG)
            .setAction(R.string.note_undo_button, view -> change(to, from, false))
            .setAnchorView(addButton.getVisibility() == View.VISIBLE ? addButton : null)
            .show();
    }

    @Override
    public void onOpen(Note note) {
        noteLauncher.launch(new Intent(this, NoteActivity.class).putExtra(NoteActivity.EXTRA_NOTE_ID, note.id));
    }

    @Override
    public void onMenu(View view, Note note) {
        var menu = new PopupMenu(this, view, Gravity.END);
        menu.getMenuInflater().inflate(R.menu.note, menu.getMenu());
        NoteActions.prepareMenu(menu.getMenu(), note);
        menu.setOnMenuItemClickListener(item -> {
            var itemId = item.getItemId();
            if (itemId == R.id.menu_note_color) {
                NoteColors.showPicker(this, note.color, color -> {
                    var changed = note.copy();
                    changed.color = color;
                    change(note, changed, false);
                });
            } else if (itemId == R.id.menu_note_share) {
                NoteActions.share(this, note);
            } else if (itemId == R.id.menu_note_delete) {
                deleteForever(note);
            } else {
                var changed = NoteActions.apply(note, itemId);
                if (changed != null)
                    change(note, changed, true);
            }
            return true;
        });
        menu.show();
    }

    @Override
    public void onToggleItem(Note note, int lineIndex) {
        if (note.isTrashed)
            return;
        var changed = note.copy();
        changed.body = Checklist.toggle(note.body, lineIndex);
        change(note, changed, false);
    }

    private void deleteForever(Note note) {
        new AlertDialog.Builder(this)
            .setTitle(R.string.note_delete_button)
            .setMessage(R.string.note_delete_alert_message_label)
            .setPositiveButton(R.string.note_delete_button,
                (dialog, which) -> {
                    store.deleteNote(note);
                    Sync.run(this, null);
                })
            .setNegativeButton(R.string.cancel_button, null)
            .show();
    }

    private void emptyTrash() {
        new AlertDialog.Builder(this)
            .setTitle(R.string.menu_options_empty_trash)
            .setMessage(R.string.main_empty_trash_alert_message_label)
            .setPositiveButton(R.string.menu_options_empty_trash,
                (dialog, which) -> {
                    store.emptyTrash();
                    Sync.run(this, null);
                })
            .setNegativeButton(R.string.cancel_button, null)
            .show();
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

import android.content.Context;
import android.util.AtomicFile;
import android.util.Log;

import nl.bplaat.plaatnotes.models.Note;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// All notes of the app, saved in a file of the app, with the changes that are not synced yet
public final class Store {
    private static final String TAG = "Store";
    /// The most notes and deletions in one sync body, more changes are sent by the next sync
    private static final int MAX_SYNC_ITEMS = 100;
    /// Like on the server, notes in the trash are deleted after 30 days
    private static final Duration TRASH_EXPIRY = Duration.ofDays(30);
    // In a section the lowest position is first, the same position the newest note first
    private static final Comparator<Note> NOTE_ORDER =
        Comparator.<Note>comparingInt(note -> note.position)
            .thenComparing(note -> Instant.parse(note.updatedAt), Comparator.reverseOrder());

    private static @Nullable Store instance;

    public static synchronized Store get(Context context) {
        if (instance == null)
            instance = new Store(new File(context.getFilesDir(), "notes.json"));
        return instance;
    }

    private final AtomicFile file;
    private final List<Runnable> listeners = new ArrayList<>();
    private List<Note> notes = new ArrayList<>();
    // Deletions that are not synced yet: id to deletion time
    private Map<String, String> deletions = new HashMap<>();
    // The server and user that the notes sync with, also after a logout to recognize them again
    private @Nullable String syncServerUrl;
    private @Nullable String syncUserId;
    private @Nullable String syncedAt;

    private Store(File file) {
        this.file = new AtomicFile(file);
        if (file.exists())
            load();
        clearExpiredTrash();
    }

    // MARK: Listeners
    public void addListener(Runnable listener) {
        listeners.add(listener);
    }

    public void removeListener(Runnable listener) {
        listeners.remove(listener);
    }

    // MARK: Notes
    public List<Note> getNotes() {
        return notes.stream().sorted(NOTE_ORDER).toList();
    }

    public @Nullable Note findNote(String id) {
        return notes.stream().filter(note -> note.id.equals(id)).findFirst().orElse(null);
    }

    /// Save a change, a new note or a note that moves to another section is put first there like on the server
    public void saveNote(Note note) {
        var old = findNote(note.id);
        var saved = note.copy();
        if (old == null || getSection(old) != getSection(saved)) {
            saved.position = notes.stream()
                                 .filter(other -> getSection(other) == getSection(saved))
                                 .mapToInt(other -> other.position - 1)
                                 .min()
                                 .orElse(0);
        }
        notes.removeIf(other -> other.id.equals(saved.id));
        saved.updatedAt = Instant.now().toString();
        saved.dirty = true;
        notes.add(saved);
        note.updatedAt = saved.updatedAt;
        save();
    }

    public void deleteNote(Note note) {
        notes.removeIf(other -> other.id.equals(note.id));
        deletions.put(note.id, Instant.now().toString());
        save();
    }

    public void emptyTrash() {
        var now = Instant.now().toString();
        for (var note : notes) {
            if (note.isTrashed)
                deletions.put(note.id, now);
        }
        notes.removeIf(note -> note.isTrashed);
        save();
    }

    private void clearExpiredTrash() {
        var expiredAt = Instant.now().minus(TRASH_EXPIRY);
        var expired =
            notes.stream().filter(note -> note.isTrashed && Instant.parse(note.updatedAt).isBefore(expiredAt)).toList();
        if (expired.isEmpty())
            return;
        var now = Instant.now().toString();
        for (var note : expired)
            deletions.put(note.id, now);
        notes.removeAll(expired);
        save();
    }

    // The trash, archive, pinned notes and other notes each have their own positions
    private static int getSection(Note note) {
        return note.isTrashed ? 0 : note.isArchived ? 1 : note.isPinned ? 2 : 3;
    }

    // MARK: Sync connection
    public @Nullable String getSyncedAt() {
        return syncedAt;
    }

    /// Sync with a server, the first sync sends everything. Deletions that are not synced yet are only kept when
    /// logging in again to the same account
    public void connect(String serverUrl, String userId) {
        if (!serverUrl.equals(syncServerUrl) || !userId.equals(syncUserId))
            deletions.clear();
        syncServerUrl = serverUrl;
        syncUserId = userId;
        syncedAt = null;
        notes.forEach(note -> note.dirty = true);
        save();
    }

    public void disconnect() {
        syncedAt = null;
        save();
    }

    // MARK: Sync
    /// The changes since the last sync for the sync endpoint
    public JSONObject createSyncBody() throws JSONException {
        var jsonNotes = new JSONArray();
        for (var note : notes) {
            if (note.dirty && jsonNotes.length() < MAX_SYNC_ITEMS)
                jsonNotes.put(note.toSyncJSON());
        }
        var jsonDeletions = new JSONArray();
        for (var deletion : deletions.entrySet()) {
            if (jsonDeletions.length() < MAX_SYNC_ITEMS)
                jsonDeletions.put(new JSONObject().put("id", deletion.getKey()).put("deletedAt", deletion.getValue()));
        }
        return new JSONObject().putOpt("since", syncedAt).put("notes", jsonNotes).put("deletions", jsonDeletions);
    }

    /// Whether a sync body is full, so more changes may wait for the next sync
    public static boolean isFullSyncBody(JSONObject body) throws JSONException {
        return body.getJSONArray("notes").length() >= MAX_SYNC_ITEMS
            || body.getJSONArray("deletions").length() >= MAX_SYNC_ITEMS;
    }

    /// Merge the response of the server, notes that changed during the request stay to be sent the next time
    public void applySync(JSONObject body, JSONObject response) throws JSONException {
        var sentUpdatedAt = new HashMap<String, String>();
        var sentNotes = body.getJSONArray("notes");
        for (var i = 0; i < sentNotes.length(); i++) {
            var note = sentNotes.getJSONObject(i);
            sentUpdatedAt.put(note.getString("id"), note.getString("updatedAt"));
        }
        var sentDeletions = body.getJSONArray("deletions");
        for (var i = 0; i < sentDeletions.length(); i++)
            deletions.remove(sentDeletions.getJSONObject(i).getString("id"));

        var serverNotes = response.getJSONArray("notes");
        for (var i = 0; i < serverNotes.length(); i++) {
            var note = Note.fromJSON(serverNotes.getJSONObject(i));
            var local = findNote(note.id);
            if (local != null && isNewerThanServer(local, sentUpdatedAt))
                continue;
            notes.removeIf(other -> other.id.equals(note.id));
            notes.add(note);
        }

        var serverDeletions = response.getJSONArray("deletions");
        Set<String> deletedIds = new HashSet<>();
        for (var i = 0; i < serverDeletions.length(); i++)
            deletedIds.add(serverDeletions.getJSONObject(i).getString("id"));
        notes.removeIf(note -> deletedIds.contains(note.id) && !isNewerThanServer(note, sentUpdatedAt));

        // The server orders the notes, notes that aren't on the server yet stay first
        var order = response.getJSONArray("order");
        var positions = new HashMap<String, Integer>();
        for (var i = 0; i < order.length(); i++)
            positions.put(order.getString(i), i);
        for (var note : notes) {
            var position = positions.get(note.id);
            note.position = position != null ? position : -1;
        }

        // The server returns every change it took, so sent notes that are still unchanged were refused and
        // aren't sent again
        for (var note : notes) {
            if (note.dirty && Objects.equals(sentUpdatedAt.get(note.id), note.updatedAt))
                note.dirty = false;
        }

        syncedAt = response.getString("syncedAt");
        save();
    }

    // A local note that is changed and not sent or changed after it was sent is newer than the server
    private static boolean isNewerThanServer(Note note, Map<String, String> sentUpdatedAt) {
        return note.dirty && !Objects.equals(sentUpdatedAt.get(note.id), note.updatedAt);
    }

    // MARK: Storage
    private void load() {
        try {
            var json = new JSONObject(new String(file.readFully(), StandardCharsets.UTF_8));
            var jsonNotes = json.getJSONArray("notes");
            for (var i = 0; i < jsonNotes.length(); i++)
                notes.add(Note.fromJSON(jsonNotes.getJSONObject(i)));
            var jsonDeletions = json.getJSONObject("deletions");
            for (var iterator = jsonDeletions.keys(); iterator.hasNext();) {
                var id = iterator.next();
                deletions.put(id, jsonDeletions.getString(id));
            }
            syncServerUrl = json.isNull("syncServerUrl") ? null : json.getString("syncServerUrl");
            syncUserId = json.isNull("syncUserId") ? null : json.getString("syncUserId");
            syncedAt = json.isNull("syncedAt") ? null : json.getString("syncedAt");
        } catch (IOException | JSONException exception) {
            // Keep the unreadable file instead of overwriting it with no notes on the next save
            Log.e(TAG, "Can't load notes", exception);
            notes.clear();
            deletions.clear();
            var baseFile = file.getBaseFile();
            if (!baseFile.renameTo(new File(baseFile.getPath() + ".broken")))
                Log.e(TAG, "Can't keep the unreadable notes");
        }
    }

    private void save() {
        FileOutputStream output = null;
        try {
            var jsonNotes = new JSONArray();
            for (var note : notes)
                jsonNotes.put(note.toJSON());
            var json = new JSONObject()
                           .put("notes", jsonNotes)
                           .put("deletions", new JSONObject(deletions))
                           .putOpt("syncServerUrl", syncServerUrl)
                           .putOpt("syncUserId", syncUserId)
                           .putOpt("syncedAt", syncedAt);
            output = file.startWrite();
            output.write(json.toString().getBytes(StandardCharsets.UTF_8));
            file.finishWrite(output);
        } catch (IOException | JSONException exception) {
            Log.e(TAG, "Can't save notes", exception);
            if (output != null)
                file.failWrite(output);
        }
        for (var listener : new ArrayList<>(listeners))
            listener.run();
    }
}

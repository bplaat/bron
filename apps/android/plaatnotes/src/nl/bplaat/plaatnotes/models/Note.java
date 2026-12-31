/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.models;

import java.time.Instant;
import java.util.Locale;
import java.util.Objects;
import java.util.UUID;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class Note {
    public String id = UUID.randomUUID().toString();
    public @Nullable String title;
    public String body = "";
    public String color = "default";
    public boolean isPinned;
    public boolean isArchived;
    public boolean isTrashed;
    public int position;
    public String createdAt = Instant.now().toString();
    public String updatedAt = createdAt;
    // Changed since the last sync
    public boolean dirty;

    public boolean matches(String query) {
        var lowerQuery = query.toLowerCase(Locale.getDefault());
        return (title != null && title.toLowerCase(Locale.getDefault()).contains(lowerQuery))
            || body.toLowerCase(Locale.getDefault()).contains(lowerQuery);
    }

    public static Note fromJSON(JSONObject json) throws JSONException {
        var note = new Note();
        note.id = json.getString("id");
        note.title = json.isNull("title") ? null : json.getString("title");
        note.body = json.getString("body");
        note.color = json.getString("color");
        note.isPinned = json.getBoolean("isPinned");
        note.isArchived = json.getBoolean("isArchived");
        note.isTrashed = json.getBoolean("isTrashed");
        note.position = json.optInt("position", 0);
        note.createdAt = json.getString("createdAt");
        note.updatedAt = json.getString("updatedAt");
        note.dirty = json.optBoolean("dirty", false);
        return note;
    }

    public JSONObject toJSON() throws JSONException {
        return toSyncJSON().put("position", position).put("dirty", dirty);
    }

    // The note for the sync endpoint
    public JSONObject toSyncJSON() throws JSONException {
        return new JSONObject()
            .put("id", id)
            .put("title", title != null ? title : JSONObject.NULL)
            .put("body", body)
            .put("color", color)
            .put("isPinned", isPinned)
            .put("isArchived", isArchived)
            .put("isTrashed", isTrashed)
            .put("createdAt", createdAt)
            .put("updatedAt", updatedAt);
    }

    public Note copy() {
        try {
            return fromJSON(toJSON());
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }

    // Whether the content is the same, so there is nothing to save
    public boolean hasSameContent(Note other) {
        return id.equals(other.id) && Objects.equals(title, other.title) && body.equals(other.body)
            && color.equals(other.color) && isPinned == other.isPinned && isArchived == other.isArchived
            && isTrashed == other.isTrashed;
    }
}

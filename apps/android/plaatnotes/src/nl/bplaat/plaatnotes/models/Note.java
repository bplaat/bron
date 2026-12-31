/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.models;

import java.util.Objects;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class Note {
    public String id = "";
    public @Nullable String title;
    public String body = "";
    public String color = "default";
    public boolean isPinned;
    public boolean isArchived;
    public boolean isTrashed;
    public String updatedAt = "";

    public static Note fromJSON(JSONObject json) throws JSONException {
        var note = new Note();
        note.id = json.getString("id");
        note.title = json.isNull("title") ? null : json.getString("title");
        note.body = json.getString("body");
        note.color = json.getString("color");
        note.isPinned = json.getBoolean("isPinned");
        note.isArchived = json.getBoolean("isArchived");
        note.isTrashed = json.getBoolean("isTrashed");
        note.updatedAt = json.getString("updatedAt");
        return note;
    }

    public JSONObject toJSON() throws JSONException {
        return new JSONObject()
            .put("id", id)
            .put("title", title != null ? title : JSONObject.NULL)
            .put("body", body)
            .put("color", color)
            .put("isPinned", isPinned)
            .put("isArchived", isArchived)
            .put("isTrashed", isTrashed)
            .put("updatedAt", updatedAt);
    }

    // The body of an update, a title can't be empty so an empty one is left out
    public JSONObject toUpdateJSON() throws JSONException {
        var json = new JSONObject()
                       .put("body", body)
                       .put("color", color)
                       .put("isPinned", isPinned)
                       .put("isArchived", isArchived)
                       .put("isTrashed", isTrashed);
        if (title != null && !title.isEmpty())
            json.put("title", title);
        return json;
    }

    public Note copy() {
        var note = new Note();
        note.id = id;
        note.title = title;
        note.body = body;
        note.color = color;
        note.isPinned = isPinned;
        note.isArchived = isArchived;
        note.isTrashed = isTrashed;
        note.updatedAt = updatedAt;
        return note;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof Note note && id.equals(note.id) && Objects.equals(title, note.title)
            && body.equals(note.body) && color.equals(note.color) && isPinned == note.isPinned
            && isArchived == note.isArchived && isTrashed == note.isTrashed;
    }

    @Override
    public int hashCode() {
        return id.hashCode();
    }
}

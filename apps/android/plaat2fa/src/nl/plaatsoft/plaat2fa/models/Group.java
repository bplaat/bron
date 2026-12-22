/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.models;

import java.time.Instant;
import java.util.UUID;

import org.json.JSONException;
import org.json.JSONObject;

public class Group {
    public String id = UUID.randomUUID().toString();
    public String name = "";
    public int position = 0;
    public String createdAt = Instant.now().toString();
    public String updatedAt = createdAt;
    // Changed since the last sync
    public boolean dirty = true;

    public Group copy() {
        var group = new Group();
        group.id = id;
        group.name = name;
        group.position = position;
        group.createdAt = createdAt;
        group.updatedAt = updatedAt;
        group.dirty = dirty;
        return group;
    }

    public static Group fromJSON(JSONObject json) throws JSONException {
        var group = new Group();
        group.id = json.getString("id");
        group.name = json.getString("name");
        group.position = json.getInt("position");
        group.createdAt = json.getString("createdAt");
        group.updatedAt = json.getString("updatedAt");
        group.dirty = json.optBoolean("dirty", false);
        return group;
    }

    public JSONObject toJSON() throws JSONException {
        return new JSONObject()
            .put("id", id)
            .put("name", name)
            .put("position", position)
            .put("createdAt", createdAt)
            .put("updatedAt", updatedAt);
    }
}

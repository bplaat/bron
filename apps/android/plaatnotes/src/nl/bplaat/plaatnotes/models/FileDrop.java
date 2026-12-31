/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.models;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class FileDrop {
    public String id = "";
    public String senderId = "";
    public String senderName = "";
    public @Nullable String senderDeviceName;
    public String recipientId = "";
    public String recipientName = "";
    public @Nullable String recipientDeviceName;
    public String name = "";
    public String mimeType = "";
    public long size;
    // The text of a text drop, null for a file
    public @Nullable String text;
    public String createdAt = "";

    public static FileDrop fromJSON(JSONObject json) throws JSONException {
        var drop = new FileDrop();
        drop.id = json.getString("id");
        drop.senderId = json.getString("senderId");
        drop.senderName = json.getString("senderName");
        drop.senderDeviceName = json.isNull("senderDeviceName") ? null : json.optString("senderDeviceName", null);
        drop.recipientId = json.getString("recipientId");
        drop.recipientName = json.getString("recipientName");
        drop.recipientDeviceName =
            json.isNull("recipientDeviceName") ? null : json.optString("recipientDeviceName", null);
        drop.name = json.getString("name");
        drop.mimeType = json.getString("mimeType");
        drop.size = json.getLong("size");
        drop.text = json.isNull("text") ? null : json.optString("text", null);
        drop.createdAt = json.getString("createdAt");
        return drop;
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.models;

import org.json.JSONException;
import org.json.JSONObject;

public class Device {
    public String id = "";
    public String name = "";
    public String platform = "";
    public boolean hasPush;

    public static Device fromJSON(JSONObject json) throws JSONException {
        var device = new Device();
        device.id = json.getString("id");
        device.name = json.getString("name");
        device.platform = json.getString("platform");
        device.hasPush = json.getBoolean("hasPush");
        return device;
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import android.text.TextUtils;

import org.json.JSONException;
import org.json.JSONObject;

/// A checkpoint as printed on the sheet, its coordinates can be RD digits, degrees, UTM or MGRS
public record Point(String id, String x, String y, String description, boolean uncertain) {
    public static Point fromJson(JSONObject json) throws JSONException {
        return new Point(json.getString("id"), json.getString("x"), json.getString("y"), json.getString("description"),
            json.getBoolean("uncertain"));
    }

    public JSONObject toJson() throws JSONException {
        return new JSONObject()
            .put("id", id)
            .put("x", x)
            .put("y", y)
            .put("description", description)
            .put("uncertain", uncertain);
    }

    /// If the coordinates are digits of the RD grid
    public boolean isRd() {
        return TextUtils.isDigitsOnly(x) && TextUtils.isDigitsOnly(y);
    }

    public Point checked() {
        return new Point(id, x, y, description, false);
    }
}

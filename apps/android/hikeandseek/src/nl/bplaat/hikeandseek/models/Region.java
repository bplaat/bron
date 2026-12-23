/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import nl.plaatsoft.android.maps.LatLng;

import org.json.JSONException;
import org.json.JSONObject;

/// A 100 km square of the RD grid where the checkpoints can be, with the closest town and their middle
public record Region(int squareX, int squareY, String town, LatLng position) {
    public static Region fromJson(JSONObject json) throws JSONException {
        var square = json.getJSONArray("square");
        return new Region(square.getInt(0), square.getInt(1), json.getString("town"),
            new LatLng(json.getDouble("lat"), json.getDouble("lon")));
    }

    public int[] square() {
        return new int[] {squareX, squareY};
    }
}

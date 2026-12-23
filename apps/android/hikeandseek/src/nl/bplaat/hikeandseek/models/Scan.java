/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import java.util.ArrayList;
import java.util.List;

import org.json.JSONException;
import org.json.JSONObject;

/// The checkpoints and the names of towns that are read from one photo
public record Scan(List<Point> points, List<String> towns) {
    public static Scan fromJson(JSONObject json) throws JSONException {
        var towns = new ArrayList<String>();
        var townsJson = json.getJSONArray("towns");
        for (var i = 0; i < townsJson.length(); i++)
            towns.add(townsJson.getString(i));
        return new Scan(Sheet.parsePoints(json.getJSONArray("points")), towns);
    }
}

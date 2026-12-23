/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import java.util.ArrayList;
import java.util.List;

import android.graphics.Color;

import nl.plaatsoft.android.maps.LatLng;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// The places of all points of a sheet and the town close to those, or only the regions where those can be.
/// There is nothing to choose when the coordinates on the sheet are complete.
public record
    Area(@Nullable String town, boolean complete, List<Region> regions, List<String> missing, List<Place> places) {
    public static Area fromJson(JSONObject json) throws JSONException {
        var regions = new ArrayList<Region>();
        var regionsJson = json.getJSONArray("areas");
        for (var i = 0; i < regionsJson.length(); i++)
            regions.add(Region.fromJson(regionsJson.getJSONObject(i)));
        var missing = new ArrayList<String>();
        var missingJson = json.getJSONArray("missing");
        for (var i = 0; i < missingJson.length(); i++)
            missing.add(missingJson.getString(i));
        var places = new ArrayList<Place>();
        var placesJson = json.getJSONArray("points");
        for (var i = 0; i < placesJson.length(); i++) {
            var place = placesJson.getJSONObject(i);
            places.add(new Place(place.getInt("x"), place.getInt("y"),
                new LatLng(place.getDouble("lat"), place.getDouble("lon")), Color.parseColor(place.getString("color")),
                place.getBoolean("outlier"), place.getBoolean("duplicate")));
        }
        return new Area(json.isNull("square") ? null : json.getString("town"), json.getBoolean("complete"), regions,
            missing, places);
    }
}

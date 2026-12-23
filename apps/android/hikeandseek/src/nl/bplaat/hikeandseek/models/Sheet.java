/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.FormatStyle;
import java.util.ArrayList;
import java.util.List;

import org.json.JSONArray;
import org.json.JSONException;
import org.jspecify.annotations.Nullable;

/// A saved sheet with its points and the digits that are left out on it
public class Sheet {
    public long id;
    public String name;
    public final long createdAt;
    public List<Point> points;
    // The first digits of the coordinates, null to find those
    public int @Nullable[] square;
    public String suffix;

    public Sheet(long id, String name, long createdAt, List<Point> points, int @Nullable[] square, String suffix) {
        this.id = id;
        this.name = name;
        this.createdAt = createdAt;
        this.points = points;
        this.square = square;
        this.suffix = suffix;
    }

    /// The day of a time in milliseconds, in the format of the user
    public static String formatDate(long time) {
        return DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
            .withZone(ZoneId.systemDefault())
            .format(Instant.ofEpochMilli(time));
    }

    public static List<Point> parsePoints(JSONArray json) throws JSONException {
        var points = new ArrayList<Point>();
        for (var i = 0; i < json.length(); i++)
            points.add(Point.fromJson(json.getJSONObject(i)));
        return points;
    }

    public JSONArray pointsJson() throws JSONException {
        return pointsJson(points);
    }

    public static JSONArray pointsJson(List<Point> points) throws JSONException {
        var json = new JSONArray();
        for (var point : points)
            json.put(point.toJson());
        return json;
    }
}

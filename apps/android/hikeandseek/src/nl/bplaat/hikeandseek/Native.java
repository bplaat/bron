/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek;

import java.time.Instant;
import java.time.temporal.ChronoUnit;
import java.util.List;

import nl.bplaat.hikeandseek.models.Area;
import nl.bplaat.hikeandseek.models.Scan;
import nl.bplaat.hikeandseek.models.Sheet;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// The Rust code of the app, errors throw a RuntimeException
@SuppressWarnings("restricted")
public final class Native {
    static {
        System.loadLibrary("hikeandseek-native");
    }

    private Native() {}

    /// Read the checkpoints from a greyscale photo of a sheet, returns the JSON of a scan. Every next scan has a higher
    /// id.
    public static native String scan(
        int id, byte[] detectionModel, byte[] recognitionModel, byte[] luma, int width, int height);

    /// Stop the scans up to this id, those throw an error
    public static native void cancelScan(int id);

    /// Add the points of another side to the points of a sheet, all are JSON
    private static native String combine(String points, String added);

    /// Find the complete coordinates of the points of a sheet, the request and response are JSON
    private static native String resolve(String request);

    /// If two texts are coordinates in one of the notations that can be on a sheet
    public static native boolean isCoordinate(String x, String y);

    /// Write a GPX file with the points of the JSON request
    private static native String writeGpx(String request);

    /// Add the checkpoints of a photo to a sheet, the towns on it can tell the area
    public static void addScan(Sheet sheet, Scan scan) {
        try {
            sheet.points = Sheet.parsePoints(
                new JSONArray(combine(sheet.pointsJson().toString(), Sheet.pointsJson(scan.points()).toString())));
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
        // The area that the user has chosen stays
        if (sheet.square == null)
            sheet.square = findSquare(sheet, scan.towns());
    }

    /// Find the places of the points, or the regions where those can be
    public static Area resolve(Sheet sheet) {
        try {
            return Area.fromJson(resolve(sheet, List.of()));
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }

    // The first digits of the coordinates when there are enough of these towns close to the points
    private static int @Nullable[] findSquare(Sheet sheet, List<String> towns) {
        try {
            var square = resolve(sheet, towns).optJSONArray("square");
            return square != null ? new int[] {square.getInt(0), square.getInt(1)} : null;
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }

    private static JSONObject resolve(Sheet sheet, List<String> towns) throws JSONException {
        var request = new JSONObject()
                          .put("points", sheet.pointsJson())
                          .put("towns", new JSONArray(towns))
                          .put("suffix", sheet.suffix);
        var square = sheet.square;
        if (square != null)
            request.put("square", new JSONArray(square));
        return new JSONObject(resolve(request.toString()));
    }

    public static String toGpx(Sheet sheet) {
        try {
            var places = resolve(sheet).places();
            var waypoints = new JSONArray();
            for (var i = 0; i < places.size(); i++) {
                var place = places.get(i);
                waypoints.put(new JSONObject()
                        .put("id", sheet.points.get(i).id())
                        .put("description", sheet.points.get(i).description())
                        .put("lat", place.position().latitude())
                        .put("lon", place.position().longitude())
                        .put("color", String.format("#%06x", place.color() & 0xffffff)));
            }
            return Native.writeGpx(new JSONObject()
                    .put("name", sheet.name)
                    .put("time", Instant.now().truncatedTo(ChronoUnit.SECONDS).toString())
                    .put("points", waypoints)
                    .toString());
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }
}

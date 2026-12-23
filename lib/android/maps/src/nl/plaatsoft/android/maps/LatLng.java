/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.maps;

/// A place on the earth in WGS84 degrees
public record LatLng(double latitude, double longitude) {
    private static final double MAX_LATITUDE = 85.0511287798066;
    private static final double EARTH_CIRCUMFERENCE = 40_075_016.686;

    /// The distance in meters
    public double distanceTo(LatLng other) {
        var latitudes = Math.sin(Math.toRadians(other.latitude - latitude) / 2);
        var longitudes = Math.sin(Math.toRadians(other.longitude - longitude) / 2);
        var chord = latitudes * latitudes
            + Math.cos(Math.toRadians(latitude)) * Math.cos(Math.toRadians(other.latitude)) * longitudes * longitudes;
        return EARTH_CIRCUMFERENCE / Math.PI * Math.asin(Math.sqrt(chord));
    }

    // The place on the square Web Mercator map from 0 to 1, with the north west at 0
    static LatLng fromMercator(double x, double y) {
        return new LatLng(Math.toDegrees(Math.atan(Math.sinh(Math.PI * (1 - 2 * y)))), x * 360 - 180);
    }

    double mercatorX() {
        return (longitude + 180) / 360;
    }

    double mercatorY() {
        var radians = Math.toRadians(Math.max(-MAX_LATITUDE, Math.min(MAX_LATITUDE, latitude)));
        return (1 - Math.log(Math.tan(radians) + 1 / Math.cos(radians)) / Math.PI) / 2;
    }

    // The width of the complete map in meters at this latitude
    double mapMeters() {
        return EARTH_CIRCUMFERENCE * Math.cos(Math.toRadians(latitude));
    }
}

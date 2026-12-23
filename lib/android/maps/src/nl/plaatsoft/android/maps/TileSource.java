/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.maps;

/// A server with map tiles of 256 pixels, the url contains {z}, {x} and {y}
public record TileSource(String url, int maxZoom, String userAgent, String attribution, String attributionUrl) {
    public static final TileSource OPENSTREETMAP = openStreetMap("AndroidMapView/1.0");

    /// The tiles of OpenStreetMap, the user agent must tell which app it is
    public static TileSource openStreetMap(String userAgent) {
        return new TileSource("https://tile.openstreetmap.org/{z}/{x}/{y}.png", 19, userAgent,
            "\u00a9 OpenStreetMap contributors", "https://www.openstreetmap.org/copyright");
    }
}

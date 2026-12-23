/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.maps;

/// A colored dot on the map with a label next to it, which can be empty
public record Marker(LatLng position, String label, int color) {}

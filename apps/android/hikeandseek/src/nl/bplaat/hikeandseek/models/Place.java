/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.models;

import nl.plaatsoft.android.maps.LatLng;

/// The place of a checkpoint in RD meters and WGS84 degrees, every group of ids on a sheet has its own color
public record Place(int x, int y, LatLng position, int color, boolean outlier, boolean duplicate) {}

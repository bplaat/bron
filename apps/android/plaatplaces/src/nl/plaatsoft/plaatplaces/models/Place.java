/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.models;

import org.jspecify.annotations.Nullable;

/// The status of a country, region, city or airport in a profile, with the year of the first visit and a note
public record Place(int type, String code, int status, @Nullable Integer year, @Nullable String note) {
    public static final int TYPE_COUNTRY = 0;
    public static final int TYPE_REGION = 1;
    public static final int TYPE_CITY = 2;
    public static final int TYPE_AIRPORT = 3;
    public static final int TYPE_COUNT = 4;

    public static final int STATUS_NONE = 0;
    public static final int STATUS_VISITED = 1;
    public static final int STATUS_LIVED = 2;
    public static final int STATUS_WISHLIST = 3;

    public Place {
        // Keep the status of imported backups in range
        status = Math.max(STATUS_NONE, Math.min(status, STATUS_WISHLIST));
    }

    public boolean isVisited() {
        return status == STATUS_VISITED || status == STATUS_LIVED;
    }
}

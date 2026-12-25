/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.models;

import java.time.LocalDate;
import java.time.temporal.ChronoUnit;
import java.util.List;

import org.jspecify.annotations.Nullable;

public record Trip(long id, String name, @Nullable LocalDate startDate, @Nullable LocalDate endDate, int transport,
    @Nullable String note, List<String> countries) {
    public static final int TRANSPORT_PLANE = 0;
    public static final int TRANSPORT_CAR = 1;
    public static final int TRANSPORT_TRAIN = 2;
    public static final int TRANSPORT_BOAT = 3;
    public static final int TRANSPORT_BUS = 4;
    public static final int TRANSPORT_BIKE = 5;
    public static final int TRANSPORT_WALK = 6;

    public Trip {
        // Keep the transport of imported backups in range
        transport = Math.max(TRANSPORT_PLANE, Math.min(transport, TRANSPORT_WALK));
    }

    /// The days of the trip with the first and last day, 0 without dates
    public long days() {
        if (startDate == null)
            return 0;
        return ChronoUnit.DAYS.between(startDate, endDate != null ? endDate : startDate) + 1;
    }
}

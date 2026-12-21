/*
 * Copyright (c) 2019-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.models;

import java.io.Serializable;
import java.time.ZonedDateTime;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;

import android.text.format.DateUtils;

public record Article(String title, String imageUrl, String date, String content, String externUrl)
    implements Serializable {
    private static final long serialVersionUID = 1;

    public CharSequence relativeDate() {
        try {
            var time = ZonedDateTime.parse(date, DateTimeFormatter.RFC_1123_DATE_TIME).toInstant().toEpochMilli();
            return DateUtils.getRelativeTimeSpanString(time, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS);
        } catch (DateTimeParseException exception) {
            return date;
        }
    }
}

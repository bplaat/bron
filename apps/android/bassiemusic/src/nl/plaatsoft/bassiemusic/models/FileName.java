/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.List;
import java.util.regex.Pattern;

import com.google.common.base.Splitter;

import org.jspecify.annotations.Nullable;

/**
 * What the name of a file without tags tells about its track, the numbers are 0 when they are not in it. See the
 * architecture page of the BassieMusic server.
 */
public record FileName(@Nullable String artist, @Nullable String album, int disc, int track, String title) {
    private static final Splitter PARTS_SPLITTER = Splitter.on(Pattern.compile(" [-\u2013] ")).trimResults();
    // A track number like `01`, or `1-01` with the disc. A year is an artist or album.
    private static final Pattern POSITION = Pattern.compile("(?:([0-9]{1,3})-)?([0-9]{1,3})");
    private static final Pattern NUMBERED_TITLE = Pattern.compile("(" + POSITION.pattern() + ")\\. (.+)");
    // YouTube downloaders put the ID of the video at the end, like ` [K1ZAX8ZC1SQ]`
    private static final Pattern VIDEO_ID = Pattern.compile("(?<=\\S)\\s* \\[[A-Za-z0-9_-]{11}\\]$");

    /** Only splits the forms that are clear, in every other form the whole name without extension is the title */
    public static FileName parse(String nameWithoutExtension) {
        var name = VIDEO_ID.matcher(nameWithoutExtension.trim()).replaceFirst("");
        var parts = PARTS_SPLITTER.splitToList(name);
        if (parts.contains(""))
            return new FileName(null, null, 0, 0, name);
        if (parts.size() == 1) {
            var matcher = NUMBERED_TITLE.matcher(name);
            if (matcher.matches())
                return ofPosition(null, null, matcher.group(1), matcher.group(4).trim());
        }
        if (parts.size() == 2) {
            return isPosition(parts.get(0)) ? ofPosition(null, null, parts.get(0), parts.get(1))
                                            : new FileName(parts.get(0), null, 0, 0, parts.get(1));
        }
        if (parts.size() == 4 && isPosition(parts.get(2)))
            return ofPosition(parts.get(0), parts.get(1), parts.get(2), parts.get(3));
        return new FileName(null, null, 0, 0, name);
    }

    private static boolean isPosition(String text) {
        return POSITION.matcher(text).matches();
    }

    private static FileName ofPosition(@Nullable String artist, @Nullable String album, String position, String title) {
        var numbers = List.of(position.split("-"));
        return new FileName(artist, album, numbers.size() == 2 ? Integer.parseInt(numbers.get(0)) : 0,
            Integer.parseInt(numbers.get(numbers.size() - 1)), title);
    }
}

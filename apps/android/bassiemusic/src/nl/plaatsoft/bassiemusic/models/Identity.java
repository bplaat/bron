/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.util.Locale;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Matches the same music in different places, see the architecture page of the BassieMusic server */
public final class Identity {
    /** The names of the server for artists that are not in the tags */
    public static final String UNKNOWN_ARTIST = "Unknown Artist";
    public static final String VARIOUS_ARTISTS = "Various Artists";

    private static final long MAX_DURATION_DIFFERENCE = 3000;

    private Identity() {}

    public static String of(String... parts) {
        return Stream.of(parts).map(Identity::normalize).collect(Collectors.joining("|"));
    }

    public static boolean isSameDuration(long a, long b) {
        return Math.abs(a - b) <= MAX_DURATION_DIFFERENCE;
    }

    static String normalize(String part) {
        var lowercase = part.toLowerCase(Locale.ROOT);
        var letters = lowercase.codePoints()
                          .filter(Identity::isLetterOrNumber)
                          .collect(StringBuilder::new, StringBuilder::appendCodePoint, StringBuilder::append)
                          .toString();
        return letters.isEmpty() ? lowercase : letters;
    }

    // The same characters as is_alphanumeric in the Rust code of the server
    private static boolean isLetterOrNumber(int c) {
        var type = Character.getType(c);
        return Character.isAlphabetic(c) || type == Character.DECIMAL_DIGIT_NUMBER || type == Character.LETTER_NUMBER
            || type == Character.OTHER_NUMBER;
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import java.text.Normalizer;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.function.Function;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Finds the items with all words of the query, by the same rules as the search of the server */
public record SearchQuery(String text) {
    private record Match<T>(T item, String text) {}

    public static SearchQuery of(String input) {
        return new SearchQuery(normalize(input));
    }

    public boolean isEmpty() {
        return text.isEmpty();
    }

    /** The items that start with the query are first, the text of an item starts with its name */
    public <T> List<T> find(List<T> items, Function<T, String> toText) {
        var words = List.of(text.split(" "));
        return items.stream()
            .map(item -> new Match<>(item, normalize(toText.apply(item))))
            .filter(match -> words.stream().allMatch(match.text::contains))
            .sorted(Comparator.comparing((Match<T> match) -> !match.text.startsWith(text)).thenComparing(Match::text))
            .map(Match::item)
            .collect(Collectors.toList());
    }

    /** Lowercase without accents and punctuation, words with only punctuation are kept */
    static String normalize(String text) {
        var folded = new StringBuilder(text.length());
        // The accents become their own characters, which are not letters
        var decomposed = Normalizer.normalize(text, Normalizer.Form.NFD).toLowerCase(Locale.ROOT);
        for (var i = 0; i < decomposed.length(); i++) {
            var c = decomposed.charAt(i);
            switch (c) {
                case '\u00e6' -> folded.append("ae");
                case '\u0153' -> folded.append("oe");
                case '\u00df' -> folded.append("ss");
                case '\u00fe' -> folded.append("th");
                case '\u00f8' -> folded.append('o');
                case '\u0142' -> folded.append('l');
                case '\u0111', '\u00f0' -> folded.append('d');
                case '\u0127' -> folded.append('h');
                case '\u0131' -> folded.append('i');
                case '\u0167' -> folded.append('t');
                default -> folded.append(c);
            }
        }
        return Stream.of(folded.toString().trim().split("\\s+"))
            .map(Identity::normalize)
            .collect(Collectors.joining(" "));
    }
}

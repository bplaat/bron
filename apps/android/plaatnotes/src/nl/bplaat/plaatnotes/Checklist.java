/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.util.regex.Pattern;

import org.jspecify.annotations.Nullable;

// Checklist items are Markdown task list lines, like the web app and Google Keep imports
public class Checklist {
    private static final Pattern ITEM = Pattern.compile("^(\\s*[-*+]\\s+)\\[([ xX])\\]\\s?(.*)$");

    public record Item(String prefix, boolean checked, String text) {}

    private Checklist() {}

    public static @Nullable Item parse(String line) {
        var matcher = ITEM.matcher(line);
        if (!matcher.matches())
            return null;
        var mark = matcher.group(2);
        return new Item(matcher.group(1), mark != null && !mark.equals(" "), matcher.group(3));
    }

    // The body with the checklist item on the line checked or unchecked
    public static String toggle(String body, int lineIndex) {
        var lines = body.split("\n", -1);
        var item = parse(lines[lineIndex]);
        if (item == null)
            return body;
        lines[lineIndex] = item.prefix() + (item.checked() ? "[ ] " : "[x] ") + item.text();
        return String.join("\n", lines);
    }

    // The text that follows a new line: the next checklist item, or null when the item was empty and ends the list
    public static @Nullable String continueLine(String line) {
        var item = parse(line);
        if (item == null)
            return null;
        return item.text().isEmpty() ? "" : item.prefix() + "[ ] ";
    }

    // A line without Markdown syntax, for the preview of a card
    public static String plain(String line) {
        return line.replaceFirst("^\\s*#{1,6}\\s+", "")
            .replaceFirst("^\\s*[-*+]\\s+", "\u2022 ")
            .replaceFirst("^\\s*>\\s?", "")
            .replaceAll("\\*\\*(.+?)\\*\\*", "$1")
            .replaceAll("(?<![\\w*])[*_](.+?)[*_](?![\\w*])", "$1")
            .replaceAll("~~(.+?)~~", "$1")
            .replaceAll("`([^`]+)`", "$1")
            .replaceAll("\\[([^\\]]+)\\]\\([^)]+\\)", "$1");
    }
}

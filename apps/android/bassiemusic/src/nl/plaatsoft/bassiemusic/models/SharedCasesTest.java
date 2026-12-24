/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import static org.junit.Assert.*;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.regex.Pattern;
import java.util.stream.Collectors;

import org.jspecify.annotations.Nullable;
import org.junit.Test;

/** Runs the test cases of the shared library of the server, so both follow the same rules */
public class SharedCasesTest {
    private static final Path FOLDER = Path.of("../../web/bassiemusic-shared/tests");
    private static final Pattern TOKEN = Pattern.compile("(?:\"([^\"]*)\"|(\\d+))\\s*(:?)");

    /** The strings and numbers of a case by their key */
    private record Case(Map<String, List<String>> values) {
        List<String> all(String key) {
            return values.getOrDefault(key, List.of());
        }

        @Nullable
        String first(String key) {
            return all(key).stream().findFirst().orElse(null);
        }

        int number(String key) {
            var value = first(key);
            return value != null ? Integer.parseInt(value) : 0;
        }

        // The tracks of a playlist are written as letters
        List<String> letters(String key) {
            return String.join("", all(key)).codePoints().mapToObj(Character::toString).collect(Collectors.toList());
        }
    }

    // There is no JSON library outside of Android, but the cases are simple enough to read without one
    private static List<Case> readCases(String name) throws IOException {
        var cases = new ArrayList<Case>();
        var matcher = TOKEN.matcher(Files.readString(FOLDER.resolve(name)));
        var firstKey = "";
        var values = new ArrayList<String>();
        while (matcher.find()) {
            var text = Objects.requireNonNullElse(matcher.group(1), Objects.requireNonNullElse(matcher.group(2), ""));
            if (matcher.group(3).isEmpty()) {
                values.add(text);
                continue;
            }
            if (cases.isEmpty())
                firstKey = text;
            if (text.equals(firstKey))
                cases.add(new Case(new HashMap<>()));
            values = new ArrayList<>();
            cases.get(cases.size() - 1).values.put(text, values);
        }
        assertFalse(cases.isEmpty());
        return cases;
    }

    @Test
    public void testFileNames() throws IOException {
        for (var item : readCases("file-names.json")) {
            var name = String.join("", item.all("name"));
            var expected = new FileName(item.first("artist"), item.first("album"), item.number("disc"),
                item.number("track"), String.join("", item.all("title")));
            assertEquals(name, expected, FileName.parse(name.substring(0, name.lastIndexOf('.'))));
        }
    }

    @Test
    public void testIdentities() throws IOException {
        for (var item : readCases("identities.json"))
            assertEquals(item.first("identity"), Identity.of(item.all("parts").toArray(new String[0])));
    }

    @Test
    public void testSearchTexts() throws IOException {
        for (var item : readCases("search-texts.json"))
            assertEquals(item.first("search"), SearchQuery.normalize(Objects.requireNonNull(item.first("text"))));
    }

    @Test
    public void testSearch() {
        var names = List.of("Say Hello", "Hello Again", "Héllo", "Goodbye");
        assertEquals(List.of("Héllo", "Hello Again", "Say Hello"), SearchQuery.of("hello").find(names, name -> name));
        assertEquals(List.of("Hello Again"), SearchQuery.of(" again HEL").find(names, name -> name));
        assertTrue(SearchQuery.of(" ").isEmpty());
    }

    @Test
    public void testPlaylists() throws IOException {
        for (var item : readCases("playlists.json")) {
            var isClientNewest = "client".equals(item.first("newest"));
            var merged = Playlist.mergeTrackIds(item.letters("base"),
                item.letters(isClientNewest ? "client" : "server"), item.letters(isClientNewest ? "server" : "client"));
            assertEquals(item.toString(), item.letters("merged"), merged);
        }
    }

    @Test
    public void testMergePlaylist() {
        var local =
            new Playlist("id", "Local", true, List.of("a", "b", "x"), "2026-01-01T00:00:00Z", "2026-01-01T00:00:02.5Z");
        var server =
            new Playlist("id", "Server", false, List.of("a", "y"), "2026-01-01T00:00:00Z", "2026-01-01T00:00:02Z");
        var base = List.of("a", "b");
        var merged = new Playlist("id", "Local", true, List.of("a", "y", "x"), local.createdAt(), local.updatedAt());
        assertEquals(merged, local.merge(base, server));
        assertEquals(merged, server.merge(base, local));
    }
}

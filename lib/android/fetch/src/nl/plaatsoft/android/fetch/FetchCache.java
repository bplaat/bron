/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.fetch;

import java.io.File;
import java.io.IOException;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.BasicFileAttributeView;
import java.nio.file.attribute.BasicFileAttributes;
import java.nio.file.attribute.FileTime;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.Map;

import android.content.Context;

// The downloaded files in the cache directory, the least recently used ones are deleted when it becomes too large. The
// modified time of a file is when it was downloaded and the access time is when it was last used.
class FetchCache {
    private record Entry(File file, long size, FileTime usedAt) {}

    private static final long MAX_SIZE = 64 * 1024 * 1024;
    // Make some space at once, so not every download has to look at all files
    private static final long TRIMMED_SIZE = MAX_SIZE / 10 * 9;

    // Unknown until the first download
    private static long size = -1;

    private FetchCache() {}

    // The file is named after the MD5 hash of the url and the headers
    static File getFile(Context context, String url, Map<String, String> headers) throws NoSuchAlgorithmException {
        var key = headers.isEmpty() ? url : url + headers;
        var hash = MessageDigest.getInstance("MD5").digest(key.getBytes(StandardCharsets.UTF_8));
        return new File(context.getCacheDir(), String.format("%032x", new BigInteger(1, hash)));
    }

    static boolean isFresh(File file, long maxAge) {
        return file.exists() && System.currentTimeMillis() - file.lastModified() < maxAge;
    }

    static File use(File file) throws IOException {
        // Set it ourselves, because Android doesn't update the access time on every read
        Files.getFileAttributeView(file.toPath(), BasicFileAttributeView.class)
            .setTimes(null, FileTime.fromMillis(System.currentTimeMillis()), null);
        return file;
    }

    static synchronized void put(File tempFile, File file) throws IOException {
        var isKnown = size >= 0;
        var added = tempFile.length() - file.length();
        Files.move(tempFile.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING);
        size += added;
        if (!isKnown || size > MAX_SIZE)
            trim(file.getParentFile());
    }

    private static void trim(File directory) throws IOException {
        var entries = new ArrayList<Entry>();
        size = 0;
        try (var paths = Files.newDirectoryStream(
                 directory.toPath(), path -> path.getFileName().toString().matches("[0-9a-f]{32}"))) {
            for (var path : paths) {
                var attributes = Files.readAttributes(path, BasicFileAttributes.class);
                entries.add(new Entry(path.toFile(), attributes.size(), attributes.lastAccessTime()));
                size += attributes.size();
            }
        }
        if (size <= MAX_SIZE)
            return;
        entries.sort(Comparator.comparing(Entry::usedAt));
        for (var entry : entries) {
            if (size <= TRIMMED_SIZE)
                break;
            Files.deleteIfExists(entry.file().toPath());
            size -= entry.size();
        }
    }
}

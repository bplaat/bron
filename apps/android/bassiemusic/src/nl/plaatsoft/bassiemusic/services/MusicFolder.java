/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.Locale;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.function.Predicate;
import java.util.regex.Pattern;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.media.MediaScannerConnection;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;
import android.webkit.MimeTypeMap;

import com.google.common.base.Splitter;

import nl.plaatsoft.bassiemusic.models.Download;

import org.jspecify.annotations.Nullable;

/** Saves downloaded music in the music folder of the device, or in a folder that the user picked */
final class MusicFolder {
    private static final String FOLDER = Environment.DIRECTORY_MUSIC + "/";
    private static final int MAX_NAME_LENGTH = 255;
    private static final Pattern INVALID_CHARACTERS = Pattern.compile("[\\\\:*?\"<>|\\p{Cntrl}]");

    private MusicFolder() {}

    /** Whether the path of the server stays inside the folder and is allowed on every storage volume */
    static boolean isValidPath(String path) {
        return Splitter.on('/').splitToList(path).stream().allMatch(name
            -> !name.trim().isEmpty() && !name.startsWith(".") && !INVALID_CHARACTERS.matcher(name).find()
                && name.getBytes(StandardCharsets.UTF_8).length <= MAX_NAME_LENGTH);
    }

    /** Whether the folder that the user picked can still be used */
    static boolean isWritable(Context context, @Nullable Uri folderUri) {
        return folderUri == null
            || context.getContentResolver().getPersistedUriPermissions().stream().anyMatch(
                permission -> permission.getUri().equals(folderUri) && permission.isWritePermission());
    }

    static boolean exists(Context context, Uri uri) {
        try (var file = context.getContentResolver().openFileDescriptor(uri, "r")) {
            return file != null;
        } catch (IOException | SecurityException | IllegalArgumentException exception) {
            return false;
        }
    }

    // Describes a file that is just saved, so changes of the user are noticed later
    private static Download createDownload(Context context, String trackId, Uri uri, String path) throws IOException {
        try (var file = context.getContentResolver().openFileDescriptor(uri, "r")) {
            var stat = Os.fstat(Objects.requireNonNull(file).getFileDescriptor());
            return new Download(trackId, uri, path, stat.st_size, stat.st_mtime);
        } catch (ErrnoException exception) {
            throw new IOException(exception);
        }
    }

    /** The path of a track in the default folder */
    static String getPath(String fileName) {
        return FOLDER + getAndroidName(fileName);
    }

    // Android sees every WebM file as a video, but it is also a valid Matroska audio file
    private static String getAndroidName(String fileName) {
        return fileName.replaceFirst("(?i)\\.webm$", ".mka");
    }

    /** Copies a file to a path in the folder, where it is only visible when it is complete */
    static Download save(Context context, @Nullable Uri folderUri, String trackId, File file, String fileName)
        throws IOException {
        var path = getAndroidName(fileName);
        if (folderUri != null)
            return saveDocument(context, folderUri, trackId, file, path);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
            return saveMedia(context, trackId, file, path);
        return saveFile(context, trackId, file, path);
    }

    private static Download saveMedia(Context context, String trackId, File file, String path) throws IOException {
        var resolver = context.getContentResolver();
        var target = getNewFile(path);
        var values = new ContentValues();
        values.put(MediaStore.Audio.Media.RELATIVE_PATH, FOLDER + path.substring(0, path.lastIndexOf('/') + 1));
        values.put(MediaStore.Audio.Media.DISPLAY_NAME, target.getName());
        values.put(MediaStore.Audio.Media.MIME_TYPE, getMimeType(path));
        values.put(MediaStore.Audio.Media.IS_PENDING, true);
        var uri = resolver.insert(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, values);
        if (uri == null)
            throw new IOException("Can't create " + target);
        try {
            copy(resolver, file, uri);
            values.clear();
            values.put(MediaStore.Audio.Media.IS_PENDING, false);
            resolver.update(uri, values, null, null);
            return createDownload(context, trackId, uri, getRelativePath(target));
        } catch (IOException | RuntimeException exception) {
            resolver.delete(uri, null, null);
            throw exception;
        }
    }

    private static Download saveFile(Context context, String trackId, File file, String path) throws IOException {
        var target = getNewFile(path);
        var folder = Objects.requireNonNull(target.getParentFile()).toPath();
        Files.createDirectories(folder);
        var partPath = folder.resolve("." + target.getName() + ".part");
        try {
            Files.copy(file.toPath(), partPath, StandardCopyOption.REPLACE_EXISTING);
            Files.move(partPath, target.toPath());
        } finally {
            Files.deleteIfExists(partPath);
        }
        var uri = new CompletableFuture<Uri>();
        MediaScannerConnection.scanFile(context, new String[] {target.getPath()}, null,
            (scannedPath, scannedUri) -> uri.complete(scannedUri != null ? scannedUri : Uri.fromFile(target)));
        return createDownload(context, trackId, uri.join(), getRelativePath(target));
    }

    private static Download saveDocument(Context context, Uri folderUri, String trackId, File file, String path)
        throws IOException {
        var resolver = context.getContentResolver();
        var parentUri =
            DocumentsContract.buildDocumentUriUsingTree(folderUri, DocumentsContract.getTreeDocumentId(folderUri));
        var names = Splitter.on('/').splitToList(path);
        for (var name : names.subList(0, names.size() - 1)) {
            var childUri = findDocument(resolver, parentUri, name);
            parentUri = childUri != null
                ? childUri
                : createDocument(resolver, parentUri, DocumentsContract.Document.MIME_TYPE_DIR, name);
        }
        var folder = parentUri;
        // The provider keeps the name as it is when it doesn't know the type
        var uri = createDocument(resolver, folder, "application/octet-stream",
            getNewName(names.get(names.size() - 1), name -> findDocument(resolver, folder, name) != null));
        try {
            copy(resolver, file, uri);
            // The IDs of files on the device are like `primary:Music/Track.mp3`
            var documentId = DocumentsContract.getDocumentId(uri);
            return createDownload(context, trackId, uri, documentId.substring(documentId.indexOf(':') + 1));
        } catch (IOException exception) {
            DocumentsContract.deleteDocument(resolver, uri);
            throw exception;
        }
    }

    private static @Nullable Uri findDocument(ContentResolver resolver, Uri parentUri, String name) {
        var childrenUri =
            DocumentsContract.buildChildDocumentsUriUsingTree(parentUri, DocumentsContract.getDocumentId(parentUri));
        try (var cursor = resolver.query(childrenUri,
                 new String[] {
                     DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME},
                 null, null, null)) {
            while (cursor != null && cursor.moveToNext()) {
                if (name.equalsIgnoreCase(cursor.getString(1)))
                    return DocumentsContract.buildDocumentUriUsingTree(parentUri, cursor.getString(0));
            }
        }
        return null;
    }

    private static Uri createDocument(ContentResolver resolver, Uri parentUri, String mimeType, String name)
        throws IOException {
        var uri = DocumentsContract.createDocument(resolver, parentUri, mimeType, name);
        if (uri == null)
            throw new FileNotFoundException("Can't create " + name);
        return uri;
    }

    /** Deletes a downloaded file and the folders that are empty after it, a file that the user changed stays */
    static void delete(Context context, Download download) {
        var resolver = context.getContentResolver();
        try {
            if (!createDownload(context, download.trackId(), download.uri(), download.path()).equals(download)) {
                Log.i("MusicFolder", "Keep the changed file " + download.path());
                return;
            }
        } catch (IOException | RuntimeException exception) {
            Log.w("MusicFolder", "The file is already gone, or from another install of the app", exception);
            return;
        }
        try {
            if (DocumentsContract.isDocumentUri(context, download.uri()))
                DocumentsContract.deleteDocument(resolver, download.uri());
            else
                resolver.delete(download.uri(), null, null);
        } catch (IOException | RuntimeException exception) {
            Log.w("MusicFolder", "Can't delete the file", exception);
        }
        if (!download.path().startsWith(FOLDER))
            return;
        var file = new File(Environment.getExternalStorageDirectory(), download.path());
        // Old versions only delete the row of the file
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            var unused = file.delete();
        }
        var folder = file.getParentFile();
        while (folder != null && getRelativePath(folder).startsWith(FOLDER) && folder.delete())
            folder = folder.getParentFile();
    }

    // MARK: Utils
    // An existing file is never overwritten
    private static File getNewFile(String path) {
        var file = new File(Environment.getExternalStorageDirectory(), FOLDER + path);
        var folder = file.getParentFile();
        return new File(folder, getNewName(file.getName(), name -> new File(folder, name).exists()));
    }

    private static String getNewName(String name, Predicate<String> exists) {
        var newName = name;
        for (var i = 2; exists.test(newName); i++) {
            var dot = Math.max(name.lastIndexOf('.'), 0);
            newName = name.substring(0, dot) + " (" + i + ")" + name.substring(dot);
        }
        return newName;
    }

    private static String getRelativePath(File file) {
        return Environment.getExternalStorageDirectory().toPath().relativize(file.toPath()).toString();
    }

    private static String getMimeType(String path) {
        var extension = path.substring(path.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        var mimeType = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        return mimeType != null ? mimeType : "audio/" + extension;
    }

    private static void copy(ContentResolver resolver, File file, Uri uri) throws IOException {
        try (var output = resolver.openOutputStream(uri, "w")) {
            Files.copy(file.toPath(), Objects.requireNonNull(output));
        }
    }
}

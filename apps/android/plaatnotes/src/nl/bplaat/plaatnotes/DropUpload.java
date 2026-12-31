/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;

import nl.plaatsoft.android.fetch.FetchException;

// Uploads a file to the server as body of the request, streamed from its content uri with progress
public class DropUpload {
    public static interface OnProgressListener {
        void onProgress(long sent, long total);
    }

    // The largest request body the server reads
    private static final long MAX_SIZE = 64 * 1024 * 1024;
    private static final int BUFFER_SIZE = 64 * 1024;
    private static final int PROGRESS_INTERVAL = 100;

    private static final Handler handler = new Handler(Looper.getMainLooper());
    private static final ExecutorService executor = Executors.newSingleThreadExecutor();

    private DropUpload() {}

    // The size is -1 when the app that shared the file doesn't tell it, then the file is read first
    public static void upload(Context context, String url, String authorization, Uri uri, String mimeType, long size,
        OnProgressListener onProgress, Runnable onLoad, Consumer<Exception> onError) {
        var contentResolver = context.getApplicationContext().getContentResolver();
        executor.execute(() -> {
            try {
                if (size > MAX_SIZE)
                    throw tooLarge();
                var input = contentResolver.openInputStream(uri);
                if (input == null)
                    throw new IOException("Can't open " + uri);
                var length = size;
                if (length < 0) {
                    try (var stream = input) {
                        var bytes = stream.readNBytes((int)MAX_SIZE + 1);
                        if (bytes.length > MAX_SIZE)
                            throw tooLarge();
                        length = bytes.length;
                        input = new ByteArrayInputStream(bytes);
                    }
                }
                send(url, authorization, input, mimeType, length, onProgress);
                handler.post(onLoad);
            } catch (Exception exception) {
                handler.post(() -> onError.accept(exception));
            }
        });
    }

    // The same error as the server sends for drops that are too large
    private static FetchException tooLarge() {
        return new FetchException(413, new byte[0]);
    }

    private static void send(String url, String authorization, InputStream input, String mimeType, long length,
        OnProgressListener onProgress) throws Exception {
        var connection = (HttpURLConnection) new URI(url).toURL().openConnection();
        try (input) {
            connection.setConnectTimeout(10_000);
            connection.setReadTimeout(60_000);
            connection.setRequestMethod("POST");
            connection.setRequestProperty("Authorization", authorization);
            connection.setRequestProperty("Content-Type", mimeType);
            connection.setDoOutput(true);
            connection.setFixedLengthStreamingMode(length);
            try (var output = connection.getOutputStream()) {
                var buffer = new byte[BUFFER_SIZE];
                var sent = 0L;
                var lastProgress = 0L;
                int read;
                while ((read = input.read(buffer)) != -1) {
                    output.write(buffer, 0, read);
                    sent += read;
                    var now = System.currentTimeMillis();
                    if (now - lastProgress > PROGRESS_INTERVAL) {
                        lastProgress = now;
                        var progress = sent;
                        handler.post(() -> onProgress.onProgress(progress, length));
                    }
                }
            }
            var status = connection.getResponseCode();
            if (status >= 400) {
                var error = connection.getErrorStream();
                throw new FetchException(status, error != null ? error.readAllBytes() : new byte[0]);
            }
            connection.getInputStream().close();
        } finally {
            connection.disconnect();
        }
    }
}

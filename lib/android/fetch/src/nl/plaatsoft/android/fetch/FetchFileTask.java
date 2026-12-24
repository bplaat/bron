/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.fetch;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import org.jspecify.annotations.Nullable;

// Downloads a large file without holding it in memory, and continues where a stopped download was. A download into a
// file starts again when the file has changed on the server, for that its ETag is kept next to it. Add an `If-Range`
// header with the ETag to do the same for a download into an output.
public class FetchFileTask {
    public static interface OnProgressListener {
        // The total is -1 when the server doesn't tell it
        void onProgress(long downloaded, long total);
    }

    public static interface OnLoadListener {
        void onLoad();
    }

    public static interface OnErrorListener {
        void onError(Exception exception);
    }

    // Opens the stream to download to, which must replace the already downloaded data when it isn't appended
    public static interface Output {
        OutputStream open(boolean isAppended) throws IOException;
    }

    private static final int PROGRESS_INTERVAL = 100;
    private static final int THREAD_COUNT = 4;
    private static final int HTTP_RANGE_NOT_SATISFIABLE = 416;

    private static final Handler handler = new Handler(Looper.getMainLooper());
    // A few threads, so a long list of downloads doesn't start all at once
    private static final ExecutorService executor = Executors.newFixedThreadPool(THREAD_COUNT);

    private final Context context;
    private @Nullable String url;
    private final Map<String, String> headers = new LinkedHashMap<>();
    private @Nullable File file;
    private @Nullable Output output;
    private long offset = 0;
    private @Nullable OnProgressListener onProgressListener;
    private @Nullable OnLoadListener onLoadListener;
    private @Nullable OnErrorListener onErrorListener;
    private boolean isPending = false;
    private boolean isLoaded = false;
    private boolean isError = false;
    private volatile boolean isCancelled = false;
    private volatile @Nullable HttpURLConnection connection;
    private @Nullable Future<?> future;

    private FetchFileTask(Context context) {
        this.context = context;
    }

    public static FetchFileTask with(Context context) {
        return new FetchFileTask(context);
    }

    public FetchFileTask load(String url) {
        this.url = url;
        return this;
    }

    public FetchFileTask header(String name, String value) {
        headers.put(name, value);
        return this;
    }

    // The data is in a `.part` file next to it until it is complete, the next download to the same file continues it
    public FetchFileTask into(File file) {
        this.file = file;
        return this;
    }

    // The offset is the size of the data that is already downloaded
    public FetchFileTask into(Output output, long offset) {
        this.output = output;
        this.offset = offset;
        return this;
    }

    public FetchFileTask progress(OnProgressListener onProgressListener) {
        this.onProgressListener = onProgressListener;
        return this;
    }

    public FetchFileTask then(OnLoadListener onLoadListener) {
        this.onLoadListener = onLoadListener;
        return this;
    }

    public FetchFileTask then(OnLoadListener onLoadListener, OnErrorListener onErrorListener) {
        this.onLoadListener = onLoadListener;
        this.onErrorListener = onErrorListener;
        return this;
    }

    public boolean isPending() {
        return isPending;
    }

    public boolean isLoaded() {
        return isLoaded;
    }

    public boolean isError() {
        return isError;
    }

    public boolean isCancelled() {
        return isCancelled;
    }

    // Stops a pending download and closes its connection. Nothing is written and no listener is called anymore after
    // this, the already downloaded data is kept to continue it later.
    public void cancel() {
        synchronized (this) {
            isCancelled = true;
        }
        isPending = false;
        if (future != null)
            future.cancel(false);
        // Closing a socket is not allowed on the main thread
        var connection = this.connection;
        if (connection != null)
            new Thread(connection::disconnect).start();
    }

    public FetchFileTask fetch() {
        isPending = true;
        future = executor.submit(() -> {
            try {
                if (file != null)
                    downloadFile(file);
                else
                    download(Objects.requireNonNull(output), offset);
                handler.post(() -> {
                    if (isCancelled)
                        return;
                    isPending = false;
                    isLoaded = true;
                    if (onLoadListener != null)
                        onLoadListener.onLoad();
                });
            } catch (Exception exception) {
                handler.post(() -> {
                    if (isCancelled)
                        return;
                    isPending = false;
                    isError = true;
                    if (onErrorListener != null) {
                        onErrorListener.onError(exception);
                    } else {
                        Log.e(context.getPackageName(), "Can't download file", exception);
                    }
                });
            }
        });
        return this;
    }

    private void downloadFile(File file) throws Exception {
        var partFile = new File(file.getPath() + ".part");
        var etagPath = new File(file.getPath() + ".etag").toPath();
        if (partFile.length() > 0 && Files.exists(etagPath))
            headers.put("If-Range", new String(Files.readAllBytes(etagPath), StandardCharsets.UTF_8));
        download(isAppended -> {
            if (!isAppended) {
                var etag = Objects.requireNonNull(connection).getHeaderField("ETag");
                // A weak ETag is not allowed in `If-Range`
                if (etag != null && !etag.startsWith("W/"))
                    Files.write(etagPath, etag.getBytes(StandardCharsets.UTF_8));
                else
                    Files.deleteIfExists(etagPath);
            }
            return new FileOutputStream(partFile, isAppended);
        }, partFile.length());
        synchronized (this) {
            throwIfCancelled();
            Files.move(partFile.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING);
            Files.deleteIfExists(etagPath);
        }
    }

    private void download(Output output, long offset) throws Exception {
        var connection = connect(offset);
        if (offset > 0 && connection.getResponseCode() == HTTP_RANGE_NOT_SATISFIABLE) {
            // There is nothing after the offset, because everything is already downloaded or the file is now smaller
            if (("bytes */" + offset).equals(connection.getHeaderField("Content-Range")))
                return;
            connection.disconnect();
            connection = connect(0);
        }
        FetchDataTask.checkStatus(connection);

        // Servers without range support send everything again
        var downloaded = connection.getResponseCode() == HttpURLConnection.HTTP_PARTIAL ? offset : 0;
        var length = connection.getContentLengthLong();
        var total = length != -1 ? downloaded + length : -1;
        try (var inputStream = connection.getInputStream(); var outputStream = open(output, downloaded > 0)) {
            var buffer = new byte[64 * 1024];
            var bytesRead = 0;
            var progressTime = 0L;
            while ((bytesRead = inputStream.read(buffer)) != -1) {
                synchronized (this) {
                    throwIfCancelled();
                    outputStream.write(buffer, 0, bytesRead);
                }
                downloaded += bytesRead;
                var time = System.currentTimeMillis();
                if (time - progressTime >= PROGRESS_INTERVAL || downloaded == total) {
                    progressTime = time;
                    postProgress(downloaded, total);
                }
            }
        }
    }

    private HttpURLConnection connect(long offset) throws Exception {
        var connection = FetchDataTask.connect(new URI(Objects.requireNonNull(url)), headers);
        // A compressed response has no known length and no useful ranges
        connection.setRequestProperty("Accept-Encoding", "identity");
        if (offset > 0)
            connection.setRequestProperty("Range", "bytes=" + offset + "-");
        this.connection = connection;
        throwIfCancelled();
        return connection;
    }

    private synchronized OutputStream open(Output output, boolean isAppended) throws IOException {
        throwIfCancelled();
        return output.open(isAppended);
    }

    private void throwIfCancelled() throws InterruptedIOException {
        if (isCancelled)
            throw new InterruptedIOException("Download is cancelled");
    }

    private void postProgress(long downloaded, long total) {
        handler.post(() -> {
            if (!isCancelled && onProgressListener != null)
                onProgressListener.onProgress(downloaded, total);
        });
    }
}

/*
 * Copyright (c) 2020-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.fetch;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.math.BigInteger;
import java.net.HttpURLConnection;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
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

public class FetchDataTask {
    public static interface OnLoadListener {
        void onLoad(byte[] data);
    }

    public static interface OnErrorListener {
        void onError(Exception exception);
    }

    private static final Handler handler = new Handler(Looper.getMainLooper());
    private static final ExecutorService executor = Executors.newCachedThreadPool();

    private final Context context;
    private @Nullable String url;
    private String method = "GET";
    private final Map<String, String> headers = new LinkedHashMap<>();
    private byte @Nullable[] body;
    private boolean isLoadedFomCache = false;
    private boolean isSavedToCache = false;
    private @Nullable OnLoadListener onLoadListener;
    private @Nullable OnErrorListener onErrorListener;
    private boolean isPending = false;
    private boolean isLoaded = false;
    private boolean isError = false;
    private boolean isCancelled = false;
    private @Nullable Future<?> future;

    private FetchDataTask(Context context) {
        this.context = context;
    }

    public static FetchDataTask with(Context context) {
        return new FetchDataTask(context);
    }

    public FetchDataTask load(String url) {
        this.url = url;
        return this;
    }

    public FetchDataTask method(String method) {
        this.method = method;
        return this;
    }

    public FetchDataTask header(String name, String value) {
        headers.put(name, value);
        return this;
    }

    public FetchDataTask body(byte[] body) {
        this.body = body;
        return this;
    }

    public FetchDataTask body(String body) {
        return body(body.getBytes(StandardCharsets.UTF_8));
    }

    // Only GET requests without headers use the cache
    public FetchDataTask withCache() {
        isLoadedFomCache = true;
        isSavedToCache = true;
        return this;
    }

    public FetchDataTask noCache() {
        isLoadedFomCache = false;
        isSavedToCache = false;
        return this;
    }

    public FetchDataTask loadFromCache(boolean isLoadedFomCache) {
        this.isLoadedFomCache = isLoadedFomCache;
        return this;
    }

    public FetchDataTask saveToCache(boolean isSavedToCache) {
        this.isSavedToCache = isSavedToCache;
        return this;
    }

    public FetchDataTask then(OnLoadListener onLoadListener) {
        this.onLoadListener = onLoadListener;
        return this;
    }

    public FetchDataTask then(OnLoadListener onLoadListener, OnErrorListener onErrorListener) {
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

    // Stops a pending fetch, the listeners aren't called anymore
    public void cancel() {
        isCancelled = true;
        isPending = false;
        if (future != null)
            future.cancel(false);
    }

    public FetchDataTask fetch() {
        isPending = true;
        future = executor.submit(() -> {
            try {
                // The application context, so a running fetch doesn't keep a closed activity alive
                var uri = new URI(Objects.requireNonNull(url));
                byte[] data;
                if (method.equals("GET") && headers.isEmpty() && body == null) {
                    data = fetchData(context.getApplicationContext(), uri, isLoadedFomCache, isSavedToCache);
                } else {
                    var byteArrayOutputStream = new ByteArrayOutputStream();
                    download(uri, method, headers, body, byteArrayOutputStream);
                    data = byteArrayOutputStream.toByteArray();
                }
                handler.post(() -> {
                    if (isCancelled)
                        return;
                    isPending = false;
                    isLoaded = true;
                    if (onLoadListener != null)
                        onLoadListener.onLoad(data);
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
                        Log.e(context.getPackageName(), "Can't fetch data", exception);
                    }
                });
            }
        });
        return this;
    }

    public static byte[] fetchData(Context context, URI uri, boolean isLoadedFomCache, boolean isSavedToCache)
        throws Exception {
        if (isSavedToCache || (isLoadedFomCache && getCacheFile(context, uri).exists()))
            return Files.readAllBytes(fetchFile(context, uri, isLoadedFomCache).toPath());

        var byteArrayOutputStream = new ByteArrayOutputStream();
        download(uri, "GET", Map.of(), null, byteArrayOutputStream);
        return byteArrayOutputStream.toByteArray();
    }

    // The cached file of the url, which is downloaded first when needed. The data is never completely in memory.
    static File fetchFile(Context context, URI uri, boolean isLoadedFomCache) throws Exception {
        var cacheFile = getCacheFile(context, uri);
        if (isLoadedFomCache && cacheFile.exists())
            return cacheFile;

        // Download to a temporary file, so other fetches never read a half written file
        var tempFile = File.createTempFile(cacheFile.getName(), null, context.getCacheDir());
        try {
            try (var fileOutputStream = new FileOutputStream(tempFile)) {
                download(uri, "GET", Map.of(), null, fileOutputStream);
            }
            Files.move(tempFile.toPath(), cacheFile.toPath(), StandardCopyOption.REPLACE_EXISTING);
        } finally {
            Files.deleteIfExists(tempFile.toPath());
        }
        return cacheFile;
    }

    // The file is named after the MD5 hash of the url
    static File getCacheFile(Context context, URI uri) throws NoSuchAlgorithmException {
        var hash = MessageDigest.getInstance("MD5").digest(uri.toString().getBytes(StandardCharsets.UTF_8));
        return new File(context.getCacheDir(), String.format("%032x", new BigInteger(1, hash)));
    }

    // A response that isn't successful throws a FetchException with its status code and body
    private static void download(URI uri, String method, Map<String, String> headers, byte @Nullable[] body,
        OutputStream outputStream) throws IOException {
        var connection = (HttpURLConnection)uri.toURL().openConnection();
        connection.setConnectTimeout(10_000);
        connection.setReadTimeout(30_000);
        try {
            connection.setRequestMethod(method);
            for (var header : headers.entrySet())
                connection.setRequestProperty(header.getKey(), header.getValue());
            if (body != null) {
                connection.setDoOutput(true);
                try (var bodyOutputStream = connection.getOutputStream()) {
                    bodyOutputStream.write(body);
                }
            }

            var status = connection.getResponseCode();
            if (status < 200 || status >= 300) {
                var errorOutputStream = new ByteArrayOutputStream();
                var errorStream = connection.getErrorStream();
                if (errorStream != null) {
                    try (errorStream) {
                        copy(errorStream, errorOutputStream);
                    }
                }
                throw new FetchException(status, errorOutputStream.toByteArray());
            }
            try (var inputStream = connection.getInputStream()) {
                copy(inputStream, outputStream);
            }
        } finally {
            connection.disconnect();
        }
    }

    private static void copy(InputStream inputStream, OutputStream outputStream) throws IOException {
        var buffer = new byte[8192];
        var bytesRead = 0;
        while ((bytesRead = inputStream.read(buffer)) != -1)
            outputStream.write(buffer, 0, bytesRead);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import android.content.Context;
import android.graphics.Bitmap;
import android.net.Uri;
import android.widget.ImageView;
import androidx.media3.common.util.BitmapLoader;
import androidx.media3.datasource.DataSourceBitmapLoader;

import com.google.common.util.concurrent.ListenableFuture;
import com.google.common.util.concurrent.SettableFuture;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.bassiemusic.Session;

import org.jspecify.annotations.Nullable;

/** Loads covers from the device and the server, a cover that can't be loaded is replaced by its fallback */
public final class Covers {
    private static final int SMALL_SIZE = 128;
    private static final int LARGE_SIZE = 512;

    private Covers() {}

    /** Items without a cover stay empty */
    public static void load(Uri uri, ImageView imageView, int width) {
        load(uri, imageView, width, image -> {}, exception -> {});
    }

    public static void load(Uri uri, ImageView imageView, int width, FetchImageTask.OnLoadListener onLoad,
        FetchImageTask.OnErrorListener onError) {
        load(imageView.getContext(), uri, imageView, width, onLoad, onError);
    }

    private static void load(Context context, Uri uri, @Nullable ImageView imageView, int width,
        FetchImageTask.OnLoadListener onLoad, FetchImageTask.OnErrorListener onError) {
        var task = FetchImageTask.with(context).width(width).fadeIn();
        var fallback = uri.getFragment();
        var url = uri.buildUpon().fragment(null).build().toString();
        var headers = Session.getInstance(context).getHeaders(uri);
        if (!headers.isEmpty())
            url += "?size=" + (width <= SMALL_SIZE ? SMALL_SIZE : LARGE_SIZE);
        headers.forEach(task::header);
        if (imageView != null)
            task.into(imageView);
        task.load(url)
            .then(onLoad,
                exception -> {
                    if (fallback != null)
                        load(context, Uri.parse(fallback), imageView, width, onLoad, onError);
                    else
                        onError.onError(exception);
                })
            .fetch();
    }

    /** Loads the covers of the media notification */
    public static class Loader implements BitmapLoader {
        private final Context context;
        private final int size;
        // For the pictures in files that are played
        private final DataSourceBitmapLoader pictureLoader;

        public Loader(Context context, int size) {
            this.context = context;
            this.size = size;
            pictureLoader =
                new DataSourceBitmapLoader.Builder(context).setMaximumOutputDimension(size).setMakeShared(true).build();
        }

        @Override
        public boolean supportsMimeType(String mimeType) {
            return pictureLoader.supportsMimeType(mimeType);
        }

        @Override
        public ListenableFuture<Bitmap> decodeBitmap(byte[] data) {
            return pictureLoader.decodeBitmap(data);
        }

        @Override
        public ListenableFuture<Bitmap> loadBitmap(Uri uri) {
            var future = SettableFuture.<Bitmap>create();
            load(context, uri, null, size, future::set, future::setException);
            return future;
        }
    }
}

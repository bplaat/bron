/*
 * Copyright (c) 2020-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.fetch;

import java.io.File;
import java.io.IOException;
import java.net.URI;
import java.nio.file.Files;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.function.Function;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.util.Log;
import android.util.LruCache;
import android.view.animation.AccelerateDecelerateInterpolator;
import android.widget.ImageView;

import org.jspecify.annotations.Nullable;

public class FetchImageTask {
    public static interface OnLoadListener {
        void onLoad(Bitmap image);
    }

    public static interface OnErrorListener {
        void onError(Exception exception);
    }

    private static final int ANIMATION_IMAGE_LOADING_TIMEOUT = 50;
    private static final int THREAD_COUNT = 4;

    private static final Handler handler = new Handler(Looper.getMainLooper());
    // A few threads, so a fast scrolled list doesn't start a thread for every image it passes
    private static final ExecutorService executor = Executors.newFixedThreadPool(THREAD_COUNT);
    // An eighth of the maximum heap, like the Android caching bitmaps guide recommends
    private static final LruCache<String, Bitmap> bitmapCache =
        new LruCache<String, Bitmap>((int)Math.min(Runtime.getRuntime().maxMemory() / 8, Integer.MAX_VALUE)) {
            @Override
            protected int sizeOf(@SuppressWarnings("null") String url, @SuppressWarnings("null") Bitmap bitmap) {
                return bitmap.getByteCount();
            }
        };

    public static @Nullable Bitmap getCached(String url) {
        return bitmapCache.get(url);
    }

    private final Context context;
    private @Nullable String url;
    private boolean isTransparent = false;
    private boolean isFadedIn = false;
    private int width = 0;
    private int loadingColor = Color.TRANSPARENT;
    private int animationDuration = 200;
    private boolean isLoadedFomCache = true;
    private boolean isSavedToCache = true;
    private long maxAge = Long.MAX_VALUE;
    private final Map<String, String> headers = new LinkedHashMap<>();
    private @Nullable OnLoadListener onLoadListener;
    private @Nullable OnErrorListener onErrorListener;
    private @Nullable ImageView imageView;
    private boolean isPending = false;
    private boolean isLoaded = false;
    private boolean isError = false;
    private boolean isCancelled = false;
    private @Nullable Future<?> future;
    private @Nullable ValueAnimator backgroundColorAnimation;
    private @Nullable ValueAnimator alphaAnimation;

    private FetchImageTask(Context context) {
        this.context = context;
    }

    public static FetchImageTask with(Context context) {
        return new FetchImageTask(context);
    }

    public FetchImageTask load(String url) {
        this.url = url;
        return this;
    }

    public FetchImageTask header(String name, String value) {
        headers.put(name, value);
        return this;
    }

    public FetchImageTask transparent() {
        this.isTransparent = true;
        return this;
    }

    public FetchImageTask fadeIn() {
        this.isFadedIn = true;
        return this;
    }

    // Decodes a large image smaller to save memory, but never narrower than this width in pixels. A width that isn't
    // positive, like MATCH_PARENT, keeps the full size.
    public FetchImageTask width(int width) {
        this.width = width;
        return this;
    }

    public FetchImageTask withCache() {
        isLoadedFomCache = true;
        isSavedToCache = true;
        return this;
    }

    public FetchImageTask noCache() {
        isLoadedFomCache = false;
        isSavedToCache = false;
        return this;
    }

    public FetchImageTask loadFromCache(boolean isLoadedFomCache) {
        this.isLoadedFomCache = isLoadedFomCache;
        return this;
    }

    public FetchImageTask saveToCache(boolean isSavedToCache) {
        this.isSavedToCache = isSavedToCache;
        return this;
    }

    // Download it again when the cached image is older than this many milliseconds, the old one is used when that fails
    public FetchImageTask maxAge(long maxAge) {
        this.maxAge = maxAge;
        return this;
    }

    public FetchImageTask loadingColor(int loadingColor) {
        this.loadingColor = loadingColor;
        return this;
    }

    public FetchImageTask animationDuration(int animationDuration) {
        this.animationDuration = animationDuration;
        return this;
    }

    public FetchImageTask then(OnLoadListener onLoadListener) {
        this.onLoadListener = onLoadListener;
        return this;
    }

    public FetchImageTask then(OnLoadListener onLoadListener, OnErrorListener onErrorListener) {
        this.onLoadListener = onLoadListener;
        this.onErrorListener = onErrorListener;
        return this;
    }

    public FetchImageTask into(ImageView imageView) {
        this.imageView = imageView;
        return this;
    }

    public @Nullable String getUrl() {
        return url;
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

    // Stops a pending fetch and its animations, the listeners aren't called anymore
    public void cancel() {
        isCancelled = true;
        isPending = false;
        if (future != null)
            future.cancel(false);
        if (backgroundColorAnimation != null)
            backgroundColorAnimation.cancel();
        if (alphaAnimation != null)
            alphaAnimation.cancel();
    }

    // Cancels the fetch that is loading into this image view, for example when a list recycles it
    public static void cancel(ImageView imageView) {
        if (imageView.getTag() instanceof FetchImageTask task)
            task.cancel();
    }

    public FetchImageTask fetch() {
        var startTime = System.currentTimeMillis();
        if (imageView != null) {
            cancel(imageView);
            imageView.setTag(this);
            imageView.setImageAlpha(255);
        }

        var cacheKey = width > 0 ? url + "#" + width : url;
        var cached = isLoadedFomCache ? bitmapCache.get(cacheKey) : null;
        if (cached != null) {
            onLoad(cached, startTime);
            return this;
        }

        if (imageView != null) {
            imageView.setImageBitmap(null);
            if (isFadedIn && isTransparent && loadingColor != Color.TRANSPARENT)
                imageView.setBackgroundColor(loadingColor);
        }

        isPending = true;
        future = executor.submit(() -> {
            try {
                var image = fetchImage(new URI(Objects.requireNonNull(url)));
                if (isSavedToCache)
                    bitmapCache.put(cacheKey, image);
                handler.post(() -> {
                    if (!isCancelled)
                        onLoad(image, startTime);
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
                        Log.e(context.getPackageName(), "Can't fetch or decode image", exception);
                    }
                });
            }
        });
        return this;
    }

    public Bitmap fetchImage(URI uri) throws Exception {
        // The application context, so a running fetch doesn't keep a closed activity alive
        var appContext = context.getApplicationContext();
        @Nullable Bitmap image;
        if ("content".equals(uri.getScheme())) {
            try (var file = appContext.getContentResolver().openFileDescriptor(Uri.parse(uri.toString()), "r")) {
                image = decodeFile(Objects.requireNonNull(file));
            }
        } else if ("file".equals(uri.getScheme())) {
            try (var file = ParcelFileDescriptor.open(new File(uri), ParcelFileDescriptor.MODE_READ_ONLY)) {
                image = decodeFile(file);
            }
        } else if (isSavedToCache
            || (isLoadedFomCache && FetchCache.getFile(appContext, uri.toString(), headers).exists())) {
            var cacheFile = FetchDataTask.fetchFile(appContext, uri, headers, isLoadedFomCache, maxAge);
            try (var file = ParcelFileDescriptor.open(cacheFile, ParcelFileDescriptor.MODE_READ_ONLY)) {
                image = decodeFile(file);
            }
            // Like the login page of a public network, so download it again the next time
            if (image == null)
                Files.deleteIfExists(cacheFile.toPath());
        } else {
            var data = FetchDataTask.fetchData(appContext, uri, headers, false, false, maxAge);
            image = decode(options -> BitmapFactory.decodeByteArray(data, 0, data.length, options));
        }
        if (image == null)
            throw new IOException("Can't decode image");
        return image;
    }

    // Decodes directly from the file, so the compressed image isn't copied to the Java heap
    private @Nullable Bitmap decodeFile(ParcelFileDescriptor file) {
        return decode(options -> BitmapFactory.decodeFileDescriptor(file.getFileDescriptor(), null, options));
    }

    private @Nullable Bitmap decode(Function<BitmapFactory.Options, @Nullable Bitmap> decoder) {
        var options = new BitmapFactory.Options();
        options.inPreferredConfig = isTransparent ? Bitmap.Config.ARGB_8888 : Bitmap.Config.RGB_565;
        if (width > 0) {
            options.inJustDecodeBounds = true;
            var unused = decoder.apply(options);
            options.inJustDecodeBounds = false;
            options.inSampleSize = Math.max(options.outWidth / width, 1);
        }
        return decoder.apply(options);
    }

    public void onLoad(Bitmap image, long startTime) {
        isPending = false;
        isLoaded = true;
        var imageView = this.imageView;
        if (imageView != null && imageView.getTag() == this) {
            imageView.setImageBitmap(image);
            if (isFadedIn && (System.currentTimeMillis() - startTime) > ANIMATION_IMAGE_LOADING_TIMEOUT) {
                if (isTransparent && imageView.getBackground() instanceof ColorDrawable background) {
                    var animation = ValueAnimator.ofArgb(background.getColor(), Color.TRANSPARENT);
                    animation.setDuration(animationDuration);
                    animation.setInterpolator(new AccelerateDecelerateInterpolator());
                    animation.addUpdateListener(
                        animator -> imageView.setBackgroundColor((int)animator.getAnimatedValue()));
                    animation.start();
                    backgroundColorAnimation = animation;
                }

                var animation = ValueAnimator.ofInt(0, 255);
                animation.setDuration(animationDuration);
                animation.setInterpolator(new AccelerateDecelerateInterpolator());
                animation.addUpdateListener(animator -> imageView.setImageAlpha((int)animator.getAnimatedValue()));
                imageView.setImageAlpha(0);
                animation.start();
                alphaAnimation = animation;
            } else if (isTransparent && loadingColor != Color.TRANSPARENT) {
                imageView.setBackgroundColor(Color.TRANSPARENT);
            }
        }
        if (onLoadListener != null)
            onLoadListener.onLoad(image);
    }
}

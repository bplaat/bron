/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.components;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Base64;
import android.view.View;
import android.widget.ImageView;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

/// Account icons are image data URLs, without icon the first letter of the service is shown
public final class AccountIcon {
    private static final int[] LETTER_COLORS = {
        0xff6366f1, 0xff0ea5e9, 0xff10b981, 0xfff59e0b, 0xffef4444, 0xffec4899, 0xff8b5cf6, 0xff14b8a6};
    // Image types an icon can have
    private static final String[] MIME_TYPES = {"image/png", "image/jpeg"};
    // Biggest icon image in bytes
    private static final int MAX_SIZE = 128 * 1024;
    // Decoded icons by their data URL
    private static final Map<String, @Nullable Bitmap> cache = new HashMap<>();

    private AccountIcon() {}

    public static void bind(TextView letterView, ImageView iconView, String service, @Nullable String icon) {
        var bitmap = icon != null ? decode(icon) : null;
        iconView.setVisibility(bitmap != null ? View.VISIBLE : View.GONE);
        letterView.setVisibility(bitmap != null ? View.GONE : View.VISIBLE);
        if (bitmap != null) {
            iconView.setImageBitmap(bitmap);
            return;
        }
        var trimmed = service.trim();
        letterView.setText(trimmed.isEmpty() ? "?" : trimmed.substring(0, 1).toUpperCase(Locale.getDefault()));
        letterView.getBackground().mutate().setTint(
            LETTER_COLORS[Math.floorMod(trimmed.hashCode(), LETTER_COLORS.length)]);
    }

    /// Image types an icon can have
    public static String[] mimeTypes() {
        return MIME_TYPES.clone();
    }

    /// Read a PNG or JPEG image of at most 128 KiB as icon data URL, null when the image is not supported
    public static @Nullable String fromImage(Context context, Uri uri) throws IOException {
        var resolver = context.getContentResolver();
        var mimeType = resolver.getType(uri);
        if (!Arrays.asList(MIME_TYPES).contains(mimeType))
            return null;
        try (var input = resolver.openInputStream(uri)) {
            if (input == null)
                throw new IOException("Can't open image");
            var output = new ByteArrayOutputStream();
            var buffer = new byte[8192];
            int read;
            while ((read = input.read(buffer)) != -1) {
                output.write(buffer, 0, read);
                if (output.size() > MAX_SIZE)
                    return null;
            }
            return "data:" + mimeType + ";base64," + Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP);
        }
    }

    private static @Nullable Bitmap decode(String icon) {
        if (!cache.containsKey(icon))
            cache.put(icon, decodeDataUrl(icon));
        return cache.get(icon);
    }

    private static @Nullable Bitmap decodeDataUrl(String icon) {
        if (!icon.startsWith("data:image/"))
            return null;
        var comma = icon.indexOf(',');
        if (comma == -1)
            return null;
        try {
            var bytes = Base64.decode(icon.substring(comma + 1), Base64.DEFAULT);
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
        } catch (IllegalArgumentException exception) {
            return null;
        }
    }
}

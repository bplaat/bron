/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.Arrays;
import java.util.List;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Matrix;
import android.media.ExifInterface;

import nl.bplaat.hikeandseek.models.Scan;

import org.json.JSONException;
import org.json.JSONObject;

/// Reads the checkpoints of a sheet from a JPEG photo
public final class Scanner {
    private static final String DETECTION_MODEL = "text-detection.onnx";
    private static final String RECOGNITION_MODEL = "text-recognition.onnx";
    // The native code cuts out the sheet, so this is enough when it only fills a part of the photo
    private static final int PHOTO_SIZE = 3200;

    private Scanner() {}

    /// The models are downloaded by the tools crate, so a build can miss them
    public static boolean isAvailable(Context context) {
        try {
            var assets = context.getAssets().list("");
            return assets != null && Arrays.asList(assets).containsAll(List.of(DETECTION_MODEL, RECOGNITION_MODEL));
        } catch (IOException exception) {
            return false;
        }
    }

    public static Scan scan(Context context, int id, byte[] jpeg) throws IOException {
        var bitmap = decode(jpeg);
        var width = bitmap.getWidth();
        var height = bitmap.getHeight();
        var pixels = new int[width * height];
        bitmap.getPixels(pixels, 0, width, 0, 0, width, height);
        bitmap.recycle();
        var luma = new byte[pixels.length];
        for (var i = 0; i < pixels.length; i++) {
            var pixel = pixels[i];
            luma[i] = (byte)(((pixel >> 16 & 0xff) * 77 + (pixel >> 8 & 0xff) * 150 + (pixel & 0xff) * 29) >> 8);
        }
        var json = Native.scan(
            id, readAsset(context, DETECTION_MODEL), readAsset(context, RECOGNITION_MODEL), luma, width, height);
        try {
            return Scan.fromJson(new JSONObject(json));
        } catch (JSONException exception) {
            throw new IOException(exception);
        }
    }

    // Decode the photo upright and not larger than needed
    private static Bitmap decode(byte[] jpeg) throws IOException {
        var bitmap = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.length);
        if (bitmap == null)
            throw new IOException("Can't decode the photo");
        var matrix = new Matrix();
        var scale = Math.min(1f, (float)PHOTO_SIZE / Math.max(bitmap.getWidth(), bitmap.getHeight()));
        matrix.setScale(scale, scale);
        var exif = new ExifInterface(new ByteArrayInputStream(jpeg));
        matrix.postRotate(
            switch (exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
                case ExifInterface.ORIENTATION_ROTATE_90 -> 90;
                case ExifInterface.ORIENTATION_ROTATE_180 -> 180;
                case ExifInterface.ORIENTATION_ROTATE_270 -> 270;
                default -> 0;
            });
        return Bitmap.createBitmap(bitmap, 0, 0, bitmap.getWidth(), bitmap.getHeight(), matrix, true);
    }

    private static byte[] readAsset(Context context, String name) throws IOException {
        try (var inputStream = context.getAssets().open(name); var outputStream = new ByteArrayOutputStream()) {
            var buffer = new byte[64 * 1024];
            int length;
            while ((length = inputStream.read(buffer)) != -1)
                outputStream.write(buffer, 0, length);
            return outputStream.toByteArray();
        }
    }
}

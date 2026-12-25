/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;

import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import androidx.core.content.FileProvider;

import nl.plaatsoft.plaatplaces.models.Place;

/// The travel map as an image to share, and the map bitmap of the widget
public class ShareImage {
    private static final int WIDTH = 1080;
    private static final int HEIGHT = 1350;
    // The world without most of Antarctica and the far north, in map units
    private static final RectF SHARE_WORLD = new RectF(-18000, MapData.millerY(-8000), 18000, MapData.millerY(5800));

    private static final float MIN_WIDTH = 4000;
    private static final int MAP_WIDTH = WIDTH - 2 * 72;
    private static final int MAP_HEIGHT = 600;

    private ShareImage() {}

    /// The part of the map with the visited countries in the aspect of the image, the world when there are none
    public static RectF visitedArea(MapData data, Places places, float aspect) {
        var area = new RectF();
        for (var country : data.countries) {
            var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
            if (place != null && place.isVisited())
                area.union(country.focus());
        }
        if (area.isEmpty())
            area.set(SHARE_WORLD);
        // Some room around the countries, not closer than a part of a continent
        area.inset(-Math.max(area.width() * 0.1f, MIN_WIDTH / 2 - area.width() / 2), -area.height() * 0.1f);
        if (area.width() / area.height() < aspect)
            area.inset((area.width() - area.height() * aspect) / 2, 0);
        else
            area.inset(0, (area.height() - area.width() / aspect) / 2);
        return area;
    }

    /// The map of an area with only the bigger countries that are not visited, so it stays clean
    public static Bitmap renderMap(
        Context context, MapData data, MapRenderer.Style style, RectF area, int width, int height) {
        var bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        var scale = Math.min(width / area.width(), height / area.height());
        var matrix = new Matrix();
        matrix.setScale(scale, scale);
        matrix.postTranslate(width / 2f - area.centerX() * scale, height / 2f - area.centerY() * scale);
        var renderer = new MapRenderer(context);
        renderer.setHideSmallLand(true);
        renderer.draw(new Canvas(bitmap), matrix, data, style, null, false, MapRenderer.MARKERS_NONE, null);
        return bitmap;
    }

    public static void share(Context context, MapData data, Places places) throws IOException {
        var bitmap = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888);
        var canvas = new Canvas(bitmap);
        var paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setShader(new LinearGradient(0, 0, WIDTH, HEIGHT, context.getColor(R.color.share_start_color),
            context.getColor(R.color.share_end_color), Shader.TileMode.CLAMP));
        canvas.drawRect(0, 0, WIDTH, HEIGHT, paint);
        paint.setShader(null);

        // Title with the name of the profile
        paint.setColor(0xffffffff);
        paint.setTypeface(Typeface.create(Typeface.DEFAULT, Typeface.BOLD));
        paint.setTextSize(64);
        canvas.drawText(context.getString(R.string.share_title, places.getProfile().name()), 72, 150, paint);

        // Map
        var renderer = new MapRenderer(context);
        var map = renderMap(context, data, renderer.statusStyle(places),
            visitedArea(data, places, (float)MAP_WIDTH / MAP_HEIGHT), MAP_WIDTH, MAP_HEIGHT);
        var mapClip = new Path();
        mapClip.addRoundRect(72, 220, 72 + MAP_WIDTH, 220 + MAP_HEIGHT, 40, 40, Path.Direction.CW);
        canvas.save();
        canvas.clipPath(mapClip);
        canvas.drawBitmap(map, 72, 220, null);
        canvas.restore();

        // Stats
        var stats = Stats.compute(data, places, places.getTrips());
        drawStat(canvas, paint, 72, 960, String.valueOf(stats.countries()),
            context.getString(R.string.passport_countries_label));
        drawStat(canvas, paint, 72 + 330, 960, Math.round(stats.worldPercent()) + "%",
            context.getString(R.string.passport_world_label));
        drawStat(canvas, paint, 72 + 660, 960, stats.continents() + "/" + MapData.CONTINENTS.size(),
            context.getString(R.string.passport_continents_label));
        drawStat(canvas, paint, 72, 1150, String.valueOf(stats.regions()),
            context.getString(R.string.passport_regions_label));
        drawStat(canvas, paint, 72 + 330, 1150, String.valueOf(stats.cities()),
            context.getString(R.string.passport_cities_label));
        drawStat(canvas, paint, 72 + 660, 1150, String.valueOf(stats.trips()),
            context.getString(R.string.passport_trips_label));

        paint.setTypeface(Typeface.DEFAULT);
        paint.setTextSize(32);
        paint.setAlpha(0xb0);
        canvas.drawText(context.getString(R.string.app_name), 72, HEIGHT - 60, paint);

        var directory = new File(context.getCacheDir(), "shared");
        if (!directory.exists() && !directory.mkdirs())
            throw new IOException("Can't create the shared directory");
        var file = new File(directory, "plaatplaces.png");
        try (var outputStream = new FileOutputStream(file)) {
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, outputStream);
        }
        var uri = FileProvider.getUriForFile(context, context.getPackageName() + ".files", file);
        var intent = new Intent(Intent.ACTION_SEND)
                         .setType("image/png")
                         .putExtra(Intent.EXTRA_STREAM, uri)
                         .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        context.startActivity(Intent.createChooser(intent, null));
    }

    private static void drawStat(Canvas canvas, Paint paint, float x, float y, String value, String label) {
        paint.setTypeface(Typeface.create(Typeface.DEFAULT, Typeface.BOLD));
        paint.setTextSize(96);
        paint.setAlpha(0xff);
        canvas.drawText(value, x, y, paint);
        paint.setTypeface(Typeface.DEFAULT);
        paint.setTextSize(36);
        paint.setAlpha(0xd0);
        canvas.drawText(label, x, y + 56, paint);
    }
}

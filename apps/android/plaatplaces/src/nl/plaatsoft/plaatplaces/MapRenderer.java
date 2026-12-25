/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.util.TypedValue;

import nl.plaatsoft.plaatplaces.MapData.Country;
import nl.plaatsoft.plaatplaces.MapData.Region;
import nl.plaatsoft.plaatplaces.models.Place;

import org.jspecify.annotations.Nullable;

/// Draws the map for the map views, the share image and the widget
public class MapRenderer {
    public static final int MARKERS_NONE = 0;
    public static final int MARKERS_CITIES = 1;
    public static final int MARKERS_AIRPORTS = 2;

    // City and airport names are drawn when less than this part of the world is visible
    private static final float MARKER_LABELS_WIDTH = 1500;

    /// The colors of the countries and regions on the map, 0 leaves a region out
    public interface Style {
        int countryColor(Country country);

        default int regionColor(Region region) {
            return 0;
        }
    }

    /// Projects a point in map units to the screen into out, false when it is not visible
    public interface Projection {
        boolean project(float x, float y, float[] out);
    }

    /// A city or airport on the map, the y is in the projected map units
    public static record Marker(int type, String code, String country, float x, float y, String label, long rank) {}

    public final int seaColor;
    public final int landColor;
    public final int visitedColor;
    public final int regionColor;
    public final int livedColor;
    public final int wishlistColor;
    public final int markerColor;
    public final int otherColor;
    public final int bothColor;
    public final int borderColor;
    private final int regionBorderColor;
    private final float density;
    private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint markerLabelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint countryLabelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint countryHaloPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint markerHaloPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint regionLabelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint regionHaloPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final List<RectF> placedLabels = new ArrayList<>();
    private final boolean dutch;
    private boolean showLabels = false;
    private boolean hideSmallLand = false;
    // The borders of all visible countries, small paths stroked on their own can glitch to a filled box on the GPU
    private final Path bordersPath = new Path();
    private @Nullable List<Country> countriesByArea;
    private final RectF visible = new RectF();
    private final Matrix inverse = new Matrix();
    private final float[] point = new float[2];
    private @Nullable List<Marker> cityMarkers;
    private @Nullable List<Marker> airportMarkers;

    public MapRenderer(Context context) {
        seaColor = context.getColor(R.color.map_sea_color);
        landColor = context.getColor(R.color.map_land_color);
        visitedColor = context.getColor(R.color.map_visited_color);
        regionColor = context.getColor(R.color.map_region_color);
        livedColor = context.getColor(R.color.map_lived_color);
        wishlistColor = context.getColor(R.color.map_wishlist_color);
        markerColor = context.getColor(R.color.map_marker_color);
        otherColor = context.getColor(R.color.map_other_color);
        bothColor = context.getColor(R.color.map_both_color);
        borderColor = context.getColor(R.color.map_border_color);
        regionBorderColor = context.getColor(R.color.map_region_border_color);
        density = context.getResources().getDisplayMetrics().density;
        strokePaint.setStyle(Paint.Style.STROKE);
        strokePaint.setStrokeJoin(Paint.Join.ROUND);

        dutch = MapData.isDutch(context);
        var medium = Typeface.create("sans-serif-medium", Typeface.NORMAL);
        setupLabel(context, countryLabelPaint, countryHaloPaint, 12, medium);
        setupLabel(context, regionLabelPaint, regionHaloPaint, 10, Typeface.DEFAULT);
        setupLabel(context, markerLabelPaint, markerHaloPaint, 11, medium);
    }

    /// Sets up the paint of a centered label and of the halo around it
    private void setupLabel(Context context, Paint paint, Paint halo, float textSize, Typeface typeface) {
        paint.setColor(context.getColor(R.color.map_label_color));
        paint.setTextSize(TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_SP, textSize, context.getResources().getDisplayMetrics()));
        paint.setTypeface(typeface);
        paint.setTextAlign(Paint.Align.CENTER);
        halo.set(paint);
        halo.setColor(context.getColor(R.color.map_label_halo_color));
        halo.setStyle(Paint.Style.STROKE);
        halo.setStrokeWidth(3 * density);
        halo.setStrokeJoin(Paint.Join.ROUND);
    }

    /// Leaves out the small ocean islands that are not colored and draws thin borders, for a clean overview
    public void setHideSmallLand(boolean hideSmallLand) {
        this.hideSmallLand = hideSmallLand;
    }

    /// Shows the names of the countries that fit on the map
    public void setShowLabels(boolean showLabels) {
        this.showLabels = showLabels;
    }

    public int statusColor(int status) {
        return switch (status) {
            case Place.STATUS_VISITED -> visitedColor;
            case Place.STATUS_LIVED -> livedColor;
            case Place.STATUS_WISHLIST -> wishlistColor;
            default -> landColor;
        };
    }

    /// The style that colors the countries and regions by their status in the selected profile
    public Style statusStyle(Places places) {
        return new Style() {
            @Override
            public int countryColor(Country country) {
                return statusColor(places.getStatus(Place.TYPE_COUNTRY, country.code()));
            }

            @Override
            public int regionColor(Region region) {
                return places.getStatus(Place.TYPE_REGION, region.code()) != Place.STATUS_NONE ? regionColor : 0;
            }
        };
    }

    /// The country colors of the places as they are now, for drawing on a background thread
    public Style snapshotStyle(MapData data, Places places) {
        var colors = new HashMap<String, Integer>();
        for (var country : data.countries)
            colors.put(country.code(), statusColor(places.getStatus(Place.TYPE_COUNTRY, country.code())));
        return country -> colors.getOrDefault(country.code(), landColor);
    }

    /// The part of the map that is visible with the matrix from map units to the canvas
    public RectF visibleRect(Matrix matrix, int width, int height) {
        matrix.invert(inverse);
        visible.set(0, 0, width, height);
        inverse.mapRect(visible);
        return visible;
    }

    /// Draws the map, the regions of the focus country or of all countries with show regions
    public void draw(Canvas canvas, Matrix matrix, MapData data, Style style, @Nullable String focusCountry,
        boolean showRegions, int markers, @Nullable Places places) {
        var scale = matrix.mapRadius(1);
        visibleRect(matrix, canvas.getWidth(), canvas.getHeight());
        canvas.drawColor(seaColor);
        canvas.save();
        canvas.concat(matrix);

        // Country fills, countries smaller than a few pixels get a dot so they can be seen and tapped
        fillPaint.setStyle(Paint.Style.FILL);
        var dotRadius = 3 * density / scale;
        var islandSize = 4 * density / scale;
        bordersPath.rewind();
        for (var country : data.countries) {
            var shape = country.shape();
            if (!RectF.intersects(visible, shape.bounds) && !visible.contains(country.labelX(), country.labelY()))
                continue;
            var color = style.countryColor(country);
            var overview = hideSmallLand && color == landColor;
            var path = overview ? shape.path(islandSize) : shape.path();
            bordersPath.addPath(path);
            fillPaint.setColor(color);
            canvas.drawPath(path, fillPaint);
            if (!overview && shape.bounds.width() * scale < 4 * density) {
                bordersPath.addCircle(country.labelX(), country.labelY(), dotRadius, Path.Direction.CW);
                canvas.drawCircle(country.labelX(), country.labelY(), dotRadius, fillPaint);
            }
        }

        // Regions with their borders
        var regions = focusCountry != null || showRegions;
        if (regions) {
            for (var region : focusCountry != null ? data.getRegions(focusCountry) : data.regions) {
                if (!RectF.intersects(visible, region.shape().bounds))
                    continue;
                var color = style.regionColor(region);
                if (color == 0)
                    continue;
                fillPaint.setColor(color);
                canvas.drawPath(region.shape().path(), fillPaint);
            }
            strokePaint.setColor(regionBorderColor);
            strokePaint.setStrokeWidth(0.6f * density / scale);
            for (var country : data.countries) {
                if (focusCountry != null && !country.code().equals(focusCountry))
                    continue;
                var borders = data.getBorders(country.code());
                if (borders != null && RectF.intersects(visible, borders.bounds))
                    canvas.drawPath(borders.path(), strokePaint);
            }
        }

        // Country borders
        strokePaint.setColor(borderColor);
        strokePaint.setStrokeWidth((hideSmallLand ? 0.4f : regions ? 1.25f : 0.75f) * density / scale);
        canvas.drawPath(bordersPath, strokePaint);
        canvas.restore();
        drawOverlay(canvas, (x, y, out) -> {
            if (!visible.contains(x, y))
                return false;
            out[0] = x;
            out[1] = y;
            matrix.mapPoints(out);
            return true;
        }, data, places, scale, visible.width(), regions, focusCountry, markers);
    }

    /// Draws the labels, cities and airports on top of a map in screen space, so they keep their size
    public void drawOverlay(Canvas canvas, Projection projection, MapData data, @Nullable Places places, float scale,
        float visibleWidth, boolean regions, @Nullable String focusCountry, int markers) {
        if (markers != MARKERS_NONE && places != null)
            drawMarkers(canvas, projection, data, places, visibleWidth, markers);
        placedLabels.clear();
        if (!showLabels)
            return;
        drawCountryLabels(canvas, projection, data, scale);
        if (regions)
            drawRegionLabels(canvas, projection, data, focusCountry, scale);
        // City and airport names only when zoomed in, so they don't cover the map
        if (places == null || visibleWidth >= MARKER_LABELS_WIDTH)
            return;
        for (var marker : markers(data, markers)) {
            var visited = places.getStatus(marker.type(), marker.code()) != Place.STATUS_NONE;
            if (isMarkerShown(marker, visited, visibleWidth) && projection.project(marker.x(), marker.y(), point)) {
                point[1] += 12 * density;
                drawLabel(canvas, marker.label(), markerLabelPaint, markerHaloPaint);
            }
        }
    }

    /// Draws the cities or airports, the visited ones are bigger and filled
    private void drawMarkers(
        Canvas canvas, Projection projection, MapData data, Places places, float visibleWidth, int markers) {
        strokePaint.setStrokeWidth(1.25f * density);
        for (var marker : markers(data, markers)) {
            var visited = places.getStatus(marker.type(), marker.code()) != Place.STATUS_NONE;
            if (!isMarkerShown(marker, visited, visibleWidth) || !projection.project(marker.x(), marker.y(), point))
                continue;
            var radius = (visited ? 5 : 3) * density;
            fillPaint.setColor(visited ? markerColor : landColor);
            strokePaint.setColor(visited ? landColor : markerColor);
            canvas.drawCircle(point[0], point[1], radius, fillPaint);
            canvas.drawCircle(point[0], point[1], radius, strokePaint);
        }
    }

    // MARK: Labels
    /// Draws the names of the countries that fit in their country, the biggest first so they win from their neighbours
    private void drawCountryLabels(Canvas canvas, Projection projection, MapData data, float scale) {
        var countries = countriesByArea;
        if (countries == null) {
            countries = new ArrayList<>(data.countries);
            countries.sort((a, b) -> Long.compare(b.area(), a.area()));
            countriesByArea = countries;
        }
        for (var country : countries) {
            var name = dutch ? country.nameNl() : country.nameEn();
            if (country.focus().width() * scale > countryLabelPaint.measureText(name) * 1.2f
                && projection.project(country.labelX(), country.labelY(), point))
                drawLabel(canvas, name, countryLabelPaint, countryHaloPaint);
        }
    }

    /// Draws the small names of the regions that fit in their region when zoomed in
    private void drawRegionLabels(
        Canvas canvas, Projection projection, MapData data, @Nullable String focusCountry, float scale) {
        for (var region : focusCountry != null ? data.getRegions(focusCountry) : data.regions) {
            var name = dutch ? region.nameNl() : region.nameEn();
            if (region.shape().bounds.width() * scale > regionLabelPaint.measureText(name) * 1.2f
                && projection.project(region.labelX(), region.labelY(), point))
                drawLabel(canvas, name, regionLabelPaint, regionHaloPaint);
        }
    }

    /// Draws a label centered on the projected point when it doesn't overlap the labels drawn before
    private void drawLabel(Canvas canvas, String text, Paint paint, Paint halo) {
        var textSize = paint.getTextSize();
        var halfWidth = paint.measureText(text) / 2 + 4 * density;
        var halfHeight = textSize / 2 + 2 * density;
        var rect = new RectF(point[0] - halfWidth, point[1] - halfHeight, point[0] + halfWidth, point[1] + halfHeight);
        for (var placed : placedLabels) {
            if (RectF.intersects(placed, rect))
                return;
        }
        placedLabels.add(rect);
        var baseline = point[1] + textSize / 3;
        canvas.drawText(text, point[0], baseline, halo);
        canvas.drawText(text, point[0], baseline, paint);
    }

    // MARK: Markers
    /// The cities or airports as markers, made once and kept
    public List<Marker> markers(MapData data, int markers) {
        if (markers == MARKERS_NONE)
            return Collections.emptyList();
        var cached = markers == MARKERS_CITIES ? cityMarkers : airportMarkers;
        if (cached != null)
            return cached;
        var list = new ArrayList<Marker>();
        if (markers == MARKERS_CITIES) {
            for (var city : data.cities) {
                list.add(new Marker(Place.TYPE_CITY, city.code(), city.country(), city.lon(), city.y(), city.name(),
                    city.population()));
            }
            cityMarkers = Collections.unmodifiableList(list);
            return cityMarkers;
        }
        for (var airport : data.airports) {
            list.add(new Marker(
                Place.TYPE_AIRPORT, airport.code(), airport.country(), airport.lon(), airport.y(), airport.code(), 0));
        }
        airportMarkers = Collections.unmodifiableList(list);
        return airportMarkers;
    }

    /// The nearest shown city or airport to a point on the screen
    public @Nullable Marker findMarker(
        Projection projection, MapData data, Places places, float visibleWidth, int markers, float x, float y) {
        Marker nearest = null;
        var nearestDistance = 24 * density;
        for (var marker : markers(data, markers)) {
            var visited = places.getStatus(marker.type(), marker.code()) != Place.STATUS_NONE;
            if (!isMarkerShown(marker, visited, visibleWidth) || !projection.project(marker.x(), marker.y(), point))
                continue;
            var distance = (float)Math.hypot(point[0] - x, point[1] - y);
            if (distance < nearestDistance) {
                nearest = marker;
                nearestDistance = distance;
            }
        }
        return nearest;
    }

    /// Visited markers are always shown, the others when zoomed in far enough for their size
    private static boolean isMarkerShown(Marker marker, boolean visited, float visibleWidth) {
        if (visited)
            return true;
        if (marker.type() == Place.TYPE_AIRPORT)
            return visibleWidth < 9000;
        if (visibleWidth > 20000)
            return marker.rank() > 5_000_000;
        if (visibleWidth > 8000)
            return marker.rank() > 1_000_000;
        if (visibleWidth > 3000)
            return marker.rank() > 500_000;
        return true;
    }
}

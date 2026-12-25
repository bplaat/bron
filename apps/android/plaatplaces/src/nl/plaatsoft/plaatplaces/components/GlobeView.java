/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;

import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;

import org.jspecify.annotations.Nullable;

/// The map on a globe in the orthographic projection, drag to rotate and pinch to zoom
public class GlobeView extends View {
    private static final float MAX_ZOOM = 20;
    private static final float MIN_MARKER_COS = 0.2f;
    // Map units in one radian
    private static final float UNITS_PER_RADIAN = (float)(18000 / Math.PI);

    /// The sines and cosines of the points of a shape, with a circle around it to skip it on the back side
    private static final class Trig {
        final float[] lons;
        final float[] sins;
        final float[] coss;
        float centerLon;
        float centerSin;
        float centerCos;
        float minCos = -1;

        Trig(int count) {
            lons = new float[count];
            sins = new float[count];
            coss = new float[count];
        }
    }

    private final MapRenderer renderer;
    private final float density;
    private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint regionStrokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Map<MapData.Shape, Trig> trigs = new HashMap<>();
    private final List<Path> countryPaths = new ArrayList<>();
    private final Path path = new Path();
    private final float[] point = new float[2];
    private float[] ring = new float[256];
    private final GestureDetector gestureDetector;
    private final ScaleGestureDetector scaleGestureDetector;
    private @Nullable MapData data;
    private MapRenderer.@Nullable Style style;
    private @Nullable Places places;
    private boolean showRegions = false;
    private int markers = MapRenderer.MARKERS_NONE;
    private MapView.@Nullable OnTapListener onTapListener;
    private double centerLon = Math.toRadians(5);
    private double centerLat = Math.toRadians(30);
    private float zoom = 1;
    // The view of a frame: sines and cosines of the center and the projected center and radius
    private float sinCenterLat;
    private float cosCenterLat;
    private float centerX;
    private float centerY;
    private float radius;

    @SuppressWarnings("this-escape")
    public GlobeView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        renderer = new MapRenderer(context);
        renderer.setShowLabels(true);
        density = context.getResources().getDisplayMetrics().density;
        path.setFillType(Path.FillType.EVEN_ODD);
        strokePaint.setStyle(Paint.Style.STROKE);
        strokePaint.setStrokeJoin(Paint.Join.ROUND);
        regionStrokePaint.setStyle(Paint.Style.STROKE);
        regionStrokePaint.setStrokeJoin(Paint.Join.ROUND);
        regionStrokePaint.setStrokeWidth(0.6f * density);
        regionStrokePaint.setColor(context.getColor(R.color.map_region_border_color));
        gestureDetector = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent event) {
                return true;
            }

            @Override
            public boolean onScroll(@Nullable MotionEvent first, MotionEvent event, float distanceX, float distanceY) {
                var radius = radius();
                centerLon += distanceX / radius;
                centerLat = Math.max(-1.4, Math.min(1.4, centerLat - distanceY / radius));
                invalidate();
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent event) {
                zoom(2);
                return true;
            }

            @Override
            public boolean onSingleTapConfirmed(MotionEvent event) {
                var listener = onTapListener;
                if (listener != null && toMap(event.getX(), event.getY()))
                    listener.onTap(point[0], MapData.millerY(point[1]), event.getX(), event.getY());
                return true;
            }
        });
        scaleGestureDetector =
            new ScaleGestureDetector(context, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                @Override
                public boolean onScale(ScaleGestureDetector detector) {
                    zoom(detector.getScaleFactor());
                    return true;
                }
            });
    }

    public void setData(MapData data, MapRenderer.Style style, Places places) {
        this.data = data;
        this.style = style;
        this.places = places;
        invalidate();
    }

    public void setStyle(MapRenderer.Style style) {
        this.style = style;
        invalidate();
    }

    public void setShowRegions(boolean showRegions) {
        this.showRegions = showRegions;
        invalidate();
    }

    public void setMarkers(int markers) {
        this.markers = markers;
        invalidate();
    }

    public void setOnTapListener(MapView.@Nullable OnTapListener onTapListener) {
        this.onTapListener = onTapListener;
    }

    /// The pixels per map unit in the middle of the globe
    public float getScale() {
        return radius() / UNITS_PER_RADIAN;
    }

    /// The width of the globe that is visible, like the visible width of the flat map
    private float visibleWidth() {
        return 18000 / zoom;
    }

    private float radius() {
        return Math.min(getWidth(), getHeight()) / 2f * 0.9f * zoom;
    }

    /// The nearest shown city or airport to a point on the screen
    public MapRenderer.@Nullable Marker findMarker(float x, float y) {
        var data = this.data;
        var places = this.places;
        if (data == null || places == null)
            return null;
        updateView();
        return renderer.findMarker(this::projectMarker, data, places, visibleWidth(), markers, x, y);
    }

    /// The point in plain map units of a point on the screen into point, false when it is not on the globe
    private boolean toMap(float x, float y) {
        var radius = radius();
        var px = (x - getWidth() / 2f) / radius;
        var py = -(y - getHeight() / 2f) / radius;
        var rho = Math.hypot(px, py);
        if (rho > 1)
            return false;
        var c = Math.asin(rho);
        var lat = rho == 0
            ? centerLat
            : Math.asin(Math.cos(c) * Math.sin(centerLat) + py * Math.sin(c) * Math.cos(centerLat) / rho);
        var lon = centerLon
            + Math.atan2(
                px * Math.sin(c), rho * Math.cos(centerLat) * Math.cos(c) - py * Math.sin(centerLat) * Math.sin(c));
        point[0] = (float)(Math.toDegrees(Math.IEEEremainder(lon, 2 * Math.PI)) * 100);
        point[1] = (float)(-Math.toDegrees(lat) * 100);
        return true;
    }

    @Override
    @SuppressWarnings("ClickableViewAccessibility")
    public boolean onTouchEvent(MotionEvent event) {
        scaleGestureDetector.onTouchEvent(event);
        gestureDetector.onTouchEvent(event);
        return true;
    }

    /// The mouse wheel zooms, for when pinching is not possible
    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_SCROLL)
            return super.onGenericMotionEvent(event);
        zoom((float)Math.pow(MapView.WHEEL_ZOOM, event.getAxisValue(MotionEvent.AXIS_VSCROLL)));
        return true;
    }

    private void zoom(float factor) {
        zoom = Math.max(0.8f, Math.min(MAX_ZOOM, zoom * factor));
        invalidate();
    }

    // MARK: Projection
    private void updateView() {
        sinCenterLat = (float)Math.sin(centerLat);
        cosCenterLat = (float)Math.cos(centerLat);
        centerX = getWidth() / 2f;
        centerY = getHeight() / 2f;
        radius = radius();
    }

    /// Projects a label or marker into out, false on the back side and near the edge where the globe is squeezed
    private boolean projectMarker(float x, float y, float[] out) {
        var lat = Math.toRadians(-MapData.plainY(y) / 100);
        var sinLat = (float)Math.sin(lat);
        var cosLat = (float)Math.cos(lat);
        var deltaLon = (float)(Math.toRadians(x / 100) - centerLon);
        var cosDelta = (float)Math.cos(deltaLon);
        out[0] = centerX + cosLat * (float)Math.sin(deltaLon) * radius;
        out[1] = centerY - (cosCenterLat * sinLat - sinCenterLat * cosLat * cosDelta) * radius;
        return sinCenterLat * sinLat + cosCenterLat * cosLat * cosDelta >= MIN_MARKER_COS;
    }

    /// The sines and cosines of a shape, made once when the shape is first drawn
    private Trig trig(MapData.Shape shape) {
        var trig = trigs.get(shape);
        if (trig != null)
            return trig;
        var points = shape.points;
        var count = points.length / 2;
        trig = new Trig(count);
        float minX = Float.MAX_VALUE, maxX = -Float.MAX_VALUE, minY = Float.MAX_VALUE, maxY = -Float.MAX_VALUE;
        for (var i = 0; i < count; i++) {
            var lat = Math.toRadians(-points[i * 2 + 1] / 100);
            trig.lons[i] = (float)Math.toRadians(points[i * 2] / 100);
            trig.sins[i] = (float)Math.sin(lat);
            trig.coss[i] = (float)Math.cos(lat);
            minX = Math.min(minX, points[i * 2]);
            maxX = Math.max(maxX, points[i * 2]);
            minY = Math.min(minY, points[i * 2 + 1]);
            maxY = Math.max(maxY, points[i * 2 + 1]);
        }
        var centerLat = Math.toRadians(-(minY + maxY) / 200);
        var size = Math.toRadians(Math.hypot(maxX - minX, maxY - minY) / 200);
        trig.centerLon = (float)Math.toRadians((minX + maxX) / 200);
        trig.centerSin = (float)Math.sin(centerLat);
        trig.centerCos = (float)Math.cos(centerLat);
        if (count > 0 && size < Math.PI / 2)
            trig.minCos = (float)-Math.sin(size);
        trigs.put(shape, trig);
        return trig;
    }

    /// Projects a shape into the path, the points of rings on the back side are put on the edge of the globe and
    /// lines on the back side are left out, false when nothing is visible
    private boolean projectShape(MapData.Shape shape, Path path) {
        path.rewind();
        var trig = trig(shape);
        var cosCenter = (float)(sinCenterLat * trig.centerSin
            + cosCenterLat * trig.centerCos * Math.cos(trig.centerLon - centerLon));
        if (cosCenter < trig.minCos)
            return false;
        var start = 0;
        for (var end : shape.ringEnds) {
            var count = (end - start) / 2;
            if (ring.length < count * 2)
                ring = new float[count * 2];
            var ringVisible = false;
            var previousVisible = false;
            for (var j = 0; j < count; j++) {
                var index = start / 2 + j;
                var deltaLon = trig.lons[index] - (float)centerLon;
                var cosDelta = (float)Math.cos(deltaLon);
                var x = trig.coss[index] * (float)Math.sin(deltaLon);
                var y = cosCenterLat * trig.sins[index] - sinCenterLat * trig.coss[index] * cosDelta;
                var visible = sinCenterLat * trig.sins[index] + cosCenterLat * trig.coss[index] * cosDelta >= 0;
                if (!visible && shape.closed) {
                    var length = (float)Math.hypot(x, y);
                    if (length > 0) {
                        x /= length;
                        y /= length;
                    }
                }
                var screenX = centerX + x * radius;
                var screenY = centerY - y * radius;
                if (shape.closed) {
                    ring[j * 2] = screenX;
                    ring[j * 2 + 1] = screenY;
                } else if (visible) {
                    if (previousVisible)
                        path.lineTo(screenX, screenY);
                    else
                        path.moveTo(screenX, screenY);
                }
                ringVisible |= visible;
                previousVisible = visible;
            }
            start = end;
            if (!shape.closed || !ringVisible)
                continue;
            path.moveTo(ring[0], ring[1]);
            for (var j = 1; j < count; j++)
                path.lineTo(ring[j * 2], ring[j * 2 + 1]);
            path.close();
        }
        return !path.isEmpty();
    }

    // MARK: Drawing
    @Override
    protected void onDraw(Canvas canvas) {
        updateView();
        fillPaint.setColor(renderer.seaColor);
        canvas.drawCircle(centerX, centerY, radius, fillPaint);
        var data = this.data;
        var style = this.style;
        if (data == null || style == null)
            return;

        // Countries
        while (countryPaths.size() < data.countries.size()) {
            var countryPath = new Path();
            countryPath.setFillType(Path.FillType.EVEN_ODD);
            countryPaths.add(countryPath);
        }
        for (var i = 0; i < data.countries.size(); i++) {
            var country = data.countries.get(i);
            var countryPath = countryPaths.get(i);
            if (!projectShape(country.shape(), countryPath))
                continue;
            fillPaint.setColor(style.countryColor(country));
            canvas.drawPath(countryPath, fillPaint);
        }

        // Regions with their borders
        if (showRegions) {
            for (var region : data.regions) {
                var color = style.regionColor(region);
                if (color == 0 || !projectShape(region.shape(), path))
                    continue;
                fillPaint.setColor(color);
                canvas.drawPath(path, fillPaint);
            }
            for (var country : data.countries) {
                var borders = data.getBorders(country.code());
                if (borders != null && projectShape(borders, path))
                    canvas.drawPath(path, regionStrokePaint);
            }
        }

        // Country borders and the edge of the globe
        strokePaint.setColor(renderer.borderColor);
        strokePaint.setStrokeWidth((showRegions ? 1.25f : 0.75f) * density);
        for (var countryPath : countryPaths) {
            if (!countryPath.isEmpty())
                canvas.drawPath(countryPath, strokePaint);
        }
        canvas.drawCircle(centerX, centerY, radius, strokePaint);

        // Labels, cities and airports
        renderer.drawOverlay(
            canvas, this::projectMarker, data, places, getScale(), visibleWidth(), showRegions, null, markers);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.maps;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.IntConsumer;
import java.util.stream.Collectors;

import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorMatrix;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.net.Uri;
import android.util.AttributeSet;
import android.util.Log;
import android.util.TypedValue;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;
import android.widget.OverScroller;

import org.jspecify.annotations.Nullable;

/// An interactive map with markers
public class MapView extends View {
    private static final String TAG = "MapView";
    // The size of the complete map at zoom 0 in dp
    private static final int TILE_SIZE = 256;
    private static final double MIN_ZOOM = 1;
    private static final double MAX_ZOOM = 20;
    // Markers close to each other don't zoom in further than this
    private static final double MAX_FIT_ZOOM = 16;
    // A missing tile is drawn with a part of a tile that is this many levels larger
    private static final int MAX_PARENTS = 6;
    private static final int FIT_PADDING = 32;
    private static final int TOUCH_SIZE = 24;
    private static final int MARKER_RADIUS = 6;
    private static final int SCALE_WIDTH = 100;

    private final float density = getResources().getDisplayMetrics().density;
    private final Paint tilePaint = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int backgroundColor;
    private final int textColor;
    private final int haloColor;
    private final RectF attributionBounds = new RectF();
    private final OverScroller scroller;
    private final GestureDetector gestureDetector;
    private final ScaleGestureDetector scaleDetector;

    private TileSource source = TileSource.OPENSTREETMAP;
    private TileLoader loader;
    private List<Marker> markers = List.of();
    private @Nullable IntConsumer markerListener;
    private @Nullable Consumer<LatLng> mapListener;
    // The middle of the view on the map from 0 to 1
    private double centerX = 0.5;
    private double centerY = 0.5;
    private double zoom = MIN_ZOOM;
    // Keep showing a part of the map of this size until the user moves it
    private boolean isFitted = false;
    private double fitX;
    private double fitY;
    private int flingX;
    private int flingY;

    public MapView(Context context) {
        this(context, null);
    }

    @SuppressWarnings("this-escape")
    public MapView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        loader = new TileLoader(context, source, this::invalidate);
        var isDark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
            == Configuration.UI_MODE_NIGHT_YES;
        backgroundColor = isDark ? 0xff22262a : 0xffdddddd;
        textColor = isDark ? 0xffeeeeee : 0xff222222;
        haloColor = isDark ? 0xcc22262a : 0xccffffff;
        if (isDark)
            tilePaint.setColorFilter(new ColorMatrixColorFilter(darkMatrix()));
        textPaint.setTextSize(
            TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 12, getResources().getDisplayMetrics()));
        scroller = new OverScroller(context);
        gestureDetector = new GestureDetector(context, new GestureListener());
        scaleDetector = new ScaleGestureDetector(context, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
            @Override
            public boolean onScale(ScaleGestureDetector detector) {
                zoomAt(Math.log(detector.getScaleFactor()) / Math.log(2), detector.getFocusX(), detector.getFocusY());
                return true;
            }
        });
    }

    // Swap light and dark but keep the hue, so water stays blue
    private static ColorMatrix darkMatrix() {
        return new ColorMatrix(new float[] {0.52f, -1.29f, -0.13f, 0, 255, -0.38f, -0.39f, -0.13f, 0, 255, -0.38f,
            -1.29f, 0.77f, 0, 255, 0, 0, 0, 1, 0});
    }

    // MARK: Properties
    public void setTileSource(TileSource source) {
        this.source = source;
        loader.load(List.of());
        loader = new TileLoader(getContext(), source, this::invalidate);
        invalidate();
    }

    public LatLng getCenter() {
        return LatLng.fromMercator(centerX, centerY);
    }

    public double getZoom() {
        return zoom;
    }

    /// Every zoom level is two times as large as the one before, at level 1 the world is 512 dp wide
    public void setView(LatLng center, double zoom) {
        isFitted = false;
        scroller.forceFinished(true);
        this.zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));
        setCenter(center.mercatorX(), center.mercatorY());
    }

    /// Change the markers without moving the map, the last ones are drawn on top
    public void setMarkers(List<Marker> markers) {
        this.markers = List.copyOf(markers);
        invalidate();
    }

    /// Move the map to show all markers
    public void fitMarkers() {
        fitPositions(markers.stream().map(Marker::position).collect(Collectors.toList()));
    }

    /// Move the map to show all these places
    public void fitPositions(List<LatLng> positions) {
        if (positions.isEmpty())
            return;
        var minX = positions.stream().mapToDouble(LatLng::mercatorX).min().orElseThrow();
        var maxX = positions.stream().mapToDouble(LatLng::mercatorX).max().orElseThrow();
        var minY = positions.stream().mapToDouble(LatLng::mercatorY).min().orElseThrow();
        var maxY = positions.stream().mapToDouble(LatLng::mercatorY).max().orElseThrow();
        fitX = maxX - minX;
        fitY = maxY - minY;
        setView(LatLng.fromMercator((minX + maxX) / 2, (minY + maxY) / 2), zoom);
        isFitted = true;
        fit();
    }

    // The size of the view is only known after the layout
    private void fit() {
        if (!isFitted || getWidth() == 0 || getHeight() == 0)
            return;
        var padding = 2 * FIT_PADDING * density;
        var size = Math.min(Math.max(1, getWidth() - padding) / Math.max(fitX, 1e-9),
            Math.max(1, getHeight() - padding) / Math.max(fitY, 1e-9));
        zoom = Math.max(MIN_ZOOM, Math.min(MAX_FIT_ZOOM, Math.log(size / (TILE_SIZE * density)) / Math.log(2)));
        invalidate();
    }

    /// The listener gets the index of the marker
    public void setOnMarkerClickListener(@Nullable IntConsumer listener) {
        markerListener = listener;
    }

    /// The listener gets the place of a tap next to the markers, or on one when these have no listener
    public void setOnMapClickListener(@Nullable Consumer<LatLng> listener) {
        mapListener = listener;
    }

    // MARK: Position
    // The size of the complete map in pixels
    private double mapSize() {
        return TILE_SIZE * density * Math.pow(2, zoom);
    }

    private void setCenter(double x, double y) {
        centerX = Math.max(0, Math.min(1, x));
        centerY = Math.max(0, Math.min(1, y));
        invalidate();
    }

    // Zoom while the place under the finger stays there
    private void zoomAt(double levels, float x, float y) {
        isFitted = false;
        var oldSize = mapSize();
        zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom + levels));
        var offset = 1 / oldSize - 1 / mapSize();
        setCenter(centerX + (x - getWidth() / 2f) * offset, centerY + (y - getHeight() / 2f) * offset);
    }

    private float screenX(double mercatorX) {
        return (float)(getWidth() / 2f + (mercatorX - centerX) * mapSize());
    }

    private float screenY(double mercatorY) {
        return (float)(getHeight() / 2f + (mercatorY - centerY) * mapSize());
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        fit();
    }

    // MARK: Touch
    private final class GestureListener extends GestureDetector.SimpleOnGestureListener {
        @Override
        public boolean onDown(MotionEvent event) {
            scroller.forceFinished(true);
            return true;
        }

        @Override
        public boolean onScroll(@Nullable MotionEvent start, MotionEvent event, float distanceX, float distanceY) {
            isFitted = false;
            setCenter(centerX + distanceX / mapSize(), centerY + distanceY / mapSize());
            return true;
        }

        @Override
        public boolean onFling(@Nullable MotionEvent start, MotionEvent event, float velocityX, float velocityY) {
            flingX = 0;
            flingY = 0;
            scroller.fling(0, 0, (int)-velocityX, (int)-velocityY, Integer.MIN_VALUE, Integer.MAX_VALUE,
                Integer.MIN_VALUE, Integer.MAX_VALUE);
            postInvalidateOnAnimation();
            return true;
        }

        @Override
        public boolean onDoubleTap(MotionEvent event) {
            zoomAt(1, event.getX(), event.getY());
            return true;
        }

        @Override
        public boolean onSingleTapConfirmed(MotionEvent event) {
            performClick();
            onTap(event.getX(), event.getY());
            return true;
        }
    }

    @Override
    @SuppressWarnings("ClickableViewAccessibility")
    public boolean onTouchEvent(MotionEvent event) {
        // A parent that scrolls would take over the drag
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN && getParent() != null)
            getParent().requestDisallowInterceptTouchEvent(true);
        scaleDetector.onTouchEvent(event);
        gestureDetector.onTouchEvent(event);
        return true;
    }

    @Override
    public void computeScroll() {
        if (!scroller.computeScrollOffset())
            return;
        setCenter(
            centerX + (scroller.getCurrX() - flingX) / mapSize(), centerY + (scroller.getCurrY() - flingY) / mapSize());
        flingX = scroller.getCurrX();
        flingY = scroller.getCurrY();
        postInvalidateOnAnimation();
    }

    private void onTap(float x, float y) {
        if (attributionBounds.contains(x, y)) {
            try {
                getContext().startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(source.attributionUrl())));
            } catch (ActivityNotFoundException exception) {
                Log.w(TAG, "No browser", exception);
            }
            return;
        }
        var marker = findMarker(x, y);
        if (marker != -1 && markerListener != null)
            markerListener.accept(marker);
        else if (mapListener != null)
            mapListener.accept(LatLng.fromMercator(
                centerX + (x - getWidth() / 2f) / mapSize(), centerY + (y - getHeight() / 2f) / mapSize()));
    }

    private int findMarker(float x, float y) {
        var best = -1;
        var bestDistance = (double)TOUCH_SIZE * density;
        for (var i = 0; i < markers.size(); i++) {
            var position = markers.get(i).position();
            var distance = Math.hypot(screenX(position.mercatorX()) - x, screenY(position.mercatorY()) - y);
            if (distance <= bestDistance) {
                best = i;
                bestDistance = distance;
            }
        }
        return best;
    }

    @Override
    protected void onDetachedFromWindow() {
        loader.load(List.of());
        super.onDetachedFromWindow();
    }

    // MARK: Drawing
    @Override
    protected void onDraw(Canvas canvas) {
        canvas.drawColor(backgroundColor);
        drawTiles(canvas);
        drawMarkers(canvas);
        drawScale(canvas);
        drawAttribution(canvas);
    }

    private void drawTiles(Canvas canvas) {
        // Tiles are 256 pixels, so use smaller ones on a sharp screen
        var tileZoom = (int)Math.round(zoom + Math.min(1, Math.log(density) / Math.log(2)));
        tileZoom = Math.max(0, Math.min(source.maxZoom(), tileZoom));
        var count = 1 << tileZoom;
        var halfWidth = getWidth() / 2f / mapSize();
        var halfHeight = getHeight() / 2f / mapSize();
        var firstX = Math.max(0, (int)Math.floor((centerX - halfWidth) * count));
        var lastX = Math.min(count - 1, (int)Math.floor((centerX + halfWidth) * count));
        var firstY = Math.max(0, (int)Math.floor((centerY - halfHeight) * count));
        var lastY = Math.min(count - 1, (int)Math.floor((centerY + halfHeight) * count));

        var tiles = new ArrayList<TileLoader.Tile>();
        for (var y = firstY; y <= lastY; y++) {
            for (var x = firstX; x <= lastX; x++)
                tiles.add(new TileLoader.Tile(tileZoom, x, y));
        }
        // Start with the tiles in the middle
        var middle = count;
        tiles.sort((a, b)
                       -> Double.compare(Math.hypot((a.x() + 0.5) / middle - centerX, (a.y() + 0.5) / middle - centerY),
                           Math.hypot((b.x() + 0.5) / middle - centerX, (b.y() + 0.5) / middle - centerY)));
        loader.load(tiles);
        for (var tile : tiles)
            drawTile(canvas, tile, count);
    }

    private void drawTile(Canvas canvas, TileLoader.Tile tile, int count) {
        // Round the edges, so there are no lines between the tiles
        var target =
            new Rect(Math.round(screenX((double)tile.x() / count)), Math.round(screenY((double)tile.y() / count)),
                Math.round(screenX((tile.x() + 1.0) / count)), Math.round(screenY((tile.y() + 1.0) / count)));
        for (var level = 0; level <= Math.min(MAX_PARENTS, tile.zoom()); level++) {
            var bitmap =
                loader.getLoaded(new TileLoader.Tile(tile.zoom() - level, tile.x() >> level, tile.y() >> level));
            if (bitmap == null)
                continue;
            var size = bitmap.getWidth() >> level;
            var mask = (1 << level) - 1;
            var left = (tile.x() & mask) * size;
            var top = (tile.y() & mask) * size;
            canvas.drawBitmap(bitmap, new Rect(left, top, left + size, top + size), target, tilePaint);
            return;
        }
    }

    private void drawMarkers(Canvas canvas) {
        var radius = MARKER_RADIUS * density;
        paint.setStyle(Paint.Style.FILL);
        for (var marker : markers) {
            var x = screenX(marker.position().mercatorX());
            var y = screenY(marker.position().mercatorY());
            paint.setColor(Color.WHITE);
            canvas.drawCircle(x, y, radius + 1.5f * density, paint);
            paint.setColor(marker.color());
            canvas.drawCircle(x, y, radius, paint);
        }

        // Only draw labels that don't cover each other, zoom in to see the others
        var labels = new ArrayList<RectF>();
        for (var marker : markers) {
            var x = screenX(marker.position().mercatorX()) + radius + 4 * density;
            var y = screenY(marker.position().mercatorY()) + textPaint.getTextSize() / 3;
            var bounds = new RectF(x, y - textPaint.getTextSize(), x + textPaint.measureText(marker.label()), y);
            if (marker.label().isEmpty() || !bounds.intersects(0, 0, getWidth(), getHeight())
                || labels.stream().anyMatch(label -> RectF.intersects(label, bounds)))
                continue;
            labels.add(bounds);
            drawText(canvas, marker.label(), x, y);
        }
    }

    // A bar with a round number of meters
    private void drawScale(Canvas canvas) {
        var metersPerPixel = getCenter().mapMeters() / mapSize();
        var maxMeters = SCALE_WIDTH * density * metersPerPixel;
        var power = Math.pow(10, Math.floor(Math.log10(maxMeters)));
        var factor = maxMeters / power;
        var meters = power * (factor >= 5 ? 5 : factor >= 2 ? 2 : 1);
        var left = 8 * density;
        var bottom = getHeight() - 8 * density;
        var right = left + (float)(meters / metersPerPixel);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(4 * density);
        paint.setColor(haloColor);
        canvas.drawLine(left - density, bottom, right + density, bottom, paint);
        paint.setStrokeWidth(2 * density);
        paint.setColor(textColor);
        canvas.drawLine(left, bottom, right, bottom, paint);
        drawText(canvas, meters >= 1000 ? (int)(meters / 1000) + " km" : Math.max(1, (int)meters) + " m", left,
            bottom - 5 * density);
    }

    private void drawAttribution(Canvas canvas) {
        var padding = 4 * density;
        var width = textPaint.measureText(source.attribution()) + 2 * padding;
        var height = textPaint.getTextSize() + 2 * padding;
        attributionBounds.set(getWidth() - width, getHeight() - height, getWidth(), getHeight());
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(haloColor);
        canvas.drawRect(attributionBounds, paint);
        textPaint.setStyle(Paint.Style.FILL);
        textPaint.setColor(textColor);
        canvas.drawText(source.attribution(), getWidth() - width + padding, getHeight() - padding * 1.5f, textPaint);
    }

    private void drawText(Canvas canvas, String text, float x, float y) {
        textPaint.setStyle(Paint.Style.STROKE);
        textPaint.setStrokeWidth(3 * density);
        textPaint.setColor(haloColor);
        canvas.drawText(text, x, y, textPaint);
        textPaint.setStyle(Paint.Style.FILL);
        textPaint.setColor(textColor);
        canvas.drawText(text, x, y, textPaint);
    }
}

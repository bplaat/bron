/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.RectF;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;
import android.widget.OverScroller;

import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;

import org.jspecify.annotations.Nullable;

/// A map that can be moved and zoomed with touch, it draws with the MapRenderer
public class MapView extends View {
    static final float WHEEL_ZOOM = 1.25f;
    private static final float MAX_ZOOM = 800;

    public interface OnTapListener {
        void onTap(float x, float y, float screenX, float screenY);
    }

    private final MapRenderer renderer;
    private final Matrix matrix = new Matrix();
    private final RectF mapped = new RectF();
    private final OverScroller scroller;
    private final GestureDetector gestureDetector;
    private final ScaleGestureDetector scaleGestureDetector;
    private @Nullable MapData data;
    private MapRenderer.@Nullable Style style;
    private @Nullable Places places;
    private @Nullable String focusCountry;
    private boolean showRegions = true;
    private int markers = MapRenderer.MARKERS_NONE;
    private @Nullable RectF pendingFocus = MapData.WORLD;
    private float @Nullable[] pendingCamera;
    private @Nullable OnTapListener onTapListener;
    private int lastFlingX;
    private int lastFlingY;

    @SuppressWarnings("this-escape")
    public MapView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        renderer = new MapRenderer(context);
        renderer.setShowLabels(true);
        scroller = new OverScroller(context);
        gestureDetector = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent event) {
                scroller.forceFinished(true);
                return true;
            }

            @Override
            public boolean onScroll(@Nullable MotionEvent first, MotionEvent event, float distanceX, float distanceY) {
                matrix.postTranslate(-distanceX, -distanceY);
                clamp();
                return true;
            }

            @Override
            public boolean onFling(@Nullable MotionEvent first, MotionEvent event, float velocityX, float velocityY) {
                lastFlingX = 0;
                lastFlingY = 0;
                scroller.fling(0, 0, (int)velocityX, (int)velocityY, Integer.MIN_VALUE, Integer.MAX_VALUE,
                    Integer.MIN_VALUE, Integer.MAX_VALUE);
                postInvalidateOnAnimation();
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent event) {
                zoom(2, event.getX(), event.getY());
                return true;
            }

            @Override
            public boolean onSingleTapConfirmed(MotionEvent event) {
                if (onTapListener != null) {
                    var position = toMap(event.getX(), event.getY());
                    onTapListener.onTap(position[0], position[1], event.getX(), event.getY());
                }
                return true;
            }
        });
        scaleGestureDetector =
            new ScaleGestureDetector(context, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                @Override
                public boolean onScale(ScaleGestureDetector detector) {
                    zoom(detector.getScaleFactor(), detector.getFocusX(), detector.getFocusY());
                    return true;
                }
            });
    }

    public MapRenderer getRenderer() {
        return renderer;
    }

    public void setData(MapData data, MapRenderer.Style style, @Nullable Places places) {
        this.data = data;
        this.style = style;
        this.places = places;
        invalidate();
    }

    public void setStyle(MapRenderer.Style style) {
        this.style = style;
        invalidate();
    }

    public void setFocusCountry(@Nullable String focusCountry) {
        this.focusCountry = focusCountry;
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

    public void setOnTapListener(@Nullable OnTapListener onTapListener) {
        this.onTapListener = onTapListener;
    }

    /// The center and the visible width in map units, to show the same part of the map later
    public float[] getCamera() {
        var visible = renderer.visibleRect(matrix, getWidth(), getHeight());
        return new float[] {visible.centerX(), visible.centerY(), visible.width()};
    }

    public void setCamera(float[] camera) {
        if (getWidth() == 0 || getHeight() == 0) {
            pendingCamera = camera.clone();
            pendingFocus = null;
            return;
        }
        var scale = getWidth() / camera[2];
        matrix.setScale(scale, scale);
        matrix.postTranslate(getWidth() / 2f - camera[0] * scale, getHeight() / 2f - camera[1] * scale);
        clamp();
    }

    /// Zooms the map so the rect in map units fits in the view
    public void focus(RectF rect) {
        if (getWidth() == 0 || getHeight() == 0) {
            pendingFocus = new RectF(rect);
            pendingCamera = null;
            return;
        }
        var padding = 24 * getResources().getDisplayMetrics().density;
        var scale = Math.min((getWidth() - 2 * padding) / Math.max(rect.width(), 1),
            (getHeight() - 2 * padding) / Math.max(rect.height(), 1));
        matrix.setScale(scale, scale);
        matrix.postTranslate(getWidth() / 2f - rect.centerX() * scale, getHeight() / 2f - rect.centerY() * scale);
        clamp();
    }

    /// The point in map units of a point in the view
    public float[] toMap(float x, float y) {
        var inverse = new Matrix();
        matrix.invert(inverse);
        var position = new float[] {x, y};
        inverse.mapPoints(position);
        return position;
    }

    /// The scale from map units to pixels
    public float getScale() {
        return matrix.mapRadius(1);
    }

    /// The city or airport near a point in the view
    public MapRenderer.@Nullable Marker findMarker(float x, float y) {
        var data = this.data;
        var places = this.places;
        if (data == null || places == null)
            return null;
        var visibleWidth = renderer.visibleRect(matrix, getWidth(), getHeight()).width();
        return renderer.findMarker((markerX, markerY, out) -> {
            out[0] = markerX;
            out[1] = markerY;
            matrix.mapPoints(out);
            return true;
        }, data, places, visibleWidth, markers, x, y);
    }

    private void zoom(float factor, float focusX, float focusY) {
        matrix.postScale(factor, factor, focusX, focusY);
        clamp();
    }

    /// Keeps the zoom between the whole world and the max zoom, and the world in view
    private void clamp() {
        var minScale = Math.min(getWidth() / MapData.WORLD.width(), getHeight() / MapData.WORLD.height());
        var scale = getScale();
        if (scale < minScale)
            matrix.postScale(minScale / scale, minScale / scale, getWidth() / 2f, getHeight() / 2f);
        if (scale > minScale * MAX_ZOOM)
            matrix.postScale(
                minScale * MAX_ZOOM / scale, minScale * MAX_ZOOM / scale, getWidth() / 2f, getHeight() / 2f);

        matrix.mapRect(mapped, MapData.WORLD);
        float dx = 0;
        float dy = 0;
        if (mapped.width() < getWidth())
            dx = getWidth() / 2f - mapped.centerX();
        else if (mapped.left > 0)
            dx = -mapped.left;
        else if (mapped.right < getWidth())
            dx = getWidth() - mapped.right;
        if (mapped.height() < getHeight())
            dy = getHeight() / 2f - mapped.centerY();
        else if (mapped.top > 0)
            dy = -mapped.top;
        else if (mapped.bottom < getHeight())
            dy = getHeight() - mapped.bottom;
        matrix.postTranslate(dx, dy);
        invalidate();
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        super.onSizeChanged(width, height, oldWidth, oldHeight);
        var camera = pendingCamera;
        var focus = pendingFocus;
        if (camera != null) {
            pendingCamera = null;
            setCamera(camera);
        } else if (focus != null) {
            pendingFocus = null;
            focus(focus);
        } else if (oldWidth > 0 && oldHeight > 0) {
            // Keep the center of the map in the center when the view is resized
            matrix.postTranslate((width - oldWidth) / 2f, (height - oldHeight) / 2f);
            clamp();
        }
    }

    @Override
    public void computeScroll() {
        if (scroller.computeScrollOffset()) {
            matrix.postTranslate(scroller.getCurrX() - lastFlingX, scroller.getCurrY() - lastFlingY);
            lastFlingX = scroller.getCurrX();
            lastFlingY = scroller.getCurrY();
            clamp();
            postInvalidateOnAnimation();
        }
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
        scroller.forceFinished(true);
        zoom((float)Math.pow(WHEEL_ZOOM, event.getAxisValue(MotionEvent.AXIS_VSCROLL)), event.getX(), event.getY());
        return true;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        var data = this.data;
        var style = this.style;
        if (data == null || style == null) {
            canvas.drawColor(renderer.seaColor);
            return;
        }
        renderer.draw(canvas, matrix, data, style, focusCountry, showRegions, markers, places);
    }
}

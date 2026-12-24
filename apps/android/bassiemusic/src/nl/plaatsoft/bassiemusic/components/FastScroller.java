/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.Locale;
import java.util.Objects;
import java.util.function.IntFunction;

import android.animation.ValueAnimator;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.util.TypedValue;
import android.view.MotionEvent;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;

import org.jspecify.annotations.Nullable;

// A fast scroller with a draggable thumb that shows a bubble with the section label of the dragged position
public class FastScroller extends RecyclerView.ItemDecoration implements RecyclerView.OnItemTouchListener {
    private static final int HIDE_DELAY = 1500;
    private static final int FADE_DURATION = 150;

    private final RecyclerView recyclerView;
    private final IntFunction<String> sectionLabel;
    private final float thumbWidth;
    private final float thumbHeight;
    private final float thumbMargin;
    private final float touchWidth;
    private final float bubbleSize;
    private final Paint thumbPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint bubblePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF rect = new RectF();
    private final Path bubblePath = new Path();
    private @Nullable ValueAnimator fadeAnimator;
    private float alpha;
    private boolean isDragging;
    private String label = "";

    private FastScroller(RecyclerView recyclerView, IntFunction<String> sectionLabel) {
        this.recyclerView = recyclerView;
        this.sectionLabel = sectionLabel;
        var context = recyclerView.getContext();
        var displayMetrics = context.getResources().getDisplayMetrics();
        thumbWidth = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 6, displayMetrics);
        thumbHeight = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 48, displayMetrics);
        thumbMargin = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 4, displayMetrics);
        touchWidth = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 48, displayMetrics);
        bubbleSize = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 64, displayMetrics);
        thumbPaint.setColor(context.getColor(R.color.accent_color));
        bubblePaint.setColor(context.getColor(R.color.accent_color));
        labelPaint.setColor(context.getColor(R.color.on_accent_color));
        labelPaint.setTextSize(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 32, displayMetrics));
        labelPaint.setTextAlign(Paint.Align.CENTER);
    }

    public static void attach(RecyclerView recyclerView, IntFunction<String> sectionLabel) {
        var fastScroller = new FastScroller(recyclerView, sectionLabel);
        recyclerView.addItemDecoration(fastScroller);
        recyclerView.addOnItemTouchListener(fastScroller);
        recyclerView.addOnScrollListener(new RecyclerView.OnScrollListener() {
            @Override
            public void onScrolled(RecyclerView recyclerView, int dx, int dy) {
                if (dy != 0)
                    fastScroller.show();
            }
        });
    }

    /** The first letter of the text that the list is sorted by */
    public static String getSectionLabel(String text) {
        return text.isEmpty() ? "" : text.substring(0, text.offsetByCodePoints(0, 1)).toUpperCase(Locale.ROOT);
    }

    private boolean isScrollable() {
        return recyclerView.computeVerticalScrollRange() > recyclerView.computeVerticalScrollExtent() * 2;
    }

    private static float clamp(float value) {
        return Math.max(0, Math.min(value, 1));
    }

    private void show() {
        if (!isScrollable())
            return;
        if (fadeAnimator != null)
            fadeAnimator.cancel();
        alpha = 1;
        recyclerView.invalidate();
        if (isDragging)
            return;

        // Fade out after a while without scrolling
        var animator = ValueAnimator.ofFloat(1, 0).setDuration(FADE_DURATION);
        animator.setStartDelay(HIDE_DELAY);
        animator.addUpdateListener(animation -> {
            alpha = (float)animation.getAnimatedValue();
            recyclerView.invalidate();
        });
        animator.start();
        fadeAnimator = animator;
    }

    private float thumbTop() {
        var scrollable = recyclerView.computeVerticalScrollRange() - recyclerView.computeVerticalScrollExtent();
        var fraction = scrollable > 0 ? (float)recyclerView.computeVerticalScrollOffset() / scrollable : 0;
        return (recyclerView.getHeight() - thumbHeight) * clamp(fraction);
    }

    private void scrollTo(float y) {
        var itemCount = Objects.requireNonNull(recyclerView.getAdapter()).getItemCount();
        if (itemCount == 0)
            return;
        // Jump straight to the row at the dragged fraction, rows all have the same height
        var fraction = clamp((y - thumbHeight / 2) / (recyclerView.getHeight() - thumbHeight));
        var range = recyclerView.computeVerticalScrollRange();
        var offset = fraction * (range - recyclerView.computeVerticalScrollExtent());
        var layoutManager = (LinearLayoutManager)Objects.requireNonNull(recyclerView.getLayoutManager());
        var columns = layoutManager instanceof GridLayoutManager grid ? grid.getSpanCount() : 1;
        var rowCount = (itemCount + columns - 1) / columns;
        var rowHeight = (float)range / rowCount;
        var row = Math.min((int)(offset / rowHeight), rowCount - 1);
        var position = row * columns;
        layoutManager.scrollToPositionWithOffset(position, -(int)(offset - row * rowHeight));
        label = sectionLabel.apply(position);
    }

    @Override
    public void onDrawOver(Canvas canvas, RecyclerView parent, RecyclerView.State state) {
        if (alpha == 0 || !isScrollable())
            return;
        var right = parent.getWidth() - thumbMargin;
        var top = thumbTop();
        thumbPaint.setAlpha((int)(alpha * 255));
        rect.set(right - thumbWidth, top, right, top + thumbHeight);
        canvas.drawRoundRect(rect, thumbWidth / 2, thumbWidth / 2, thumbPaint);

        // Bubble with a sharp corner pointing at the thumb, like the system contacts app
        if (isDragging && !label.isEmpty()) {
            var bubbleRight = right - thumbWidth - thumbMargin * 2;
            var bubbleBottom = Math.max(top + thumbHeight / 2, bubbleSize);
            var radius = bubbleSize / 2;
            rect.set(bubbleRight - bubbleSize, bubbleBottom - bubbleSize, bubbleRight, bubbleBottom);
            bubblePath.reset();
            bubblePath.addRoundRect(
                rect, new float[] {radius, radius, radius, radius, 0, 0, radius, radius}, Path.Direction.CW);
            canvas.drawPath(bubblePath, bubblePaint);
            var textY = rect.centerY() - (labelPaint.descent() + labelPaint.ascent()) / 2;
            canvas.drawText(label, rect.centerX(), textY, labelPaint);
        }
    }

    @Override
    public boolean onInterceptTouchEvent(RecyclerView recyclerView, MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN || alpha == 0 || !isScrollable())
            return false;
        var top = thumbTop();
        if (event.getX() < recyclerView.getWidth() - touchWidth || event.getY() < top - thumbHeight / 2
            || event.getY() > top + thumbHeight * 1.5f)
            return false;
        isDragging = true;
        recyclerView.getParent().requestDisallowInterceptTouchEvent(true);
        recyclerView.stopScroll();
        show();
        scrollTo(event.getY());
        return true;
    }

    @Override
    public void onTouchEvent(RecyclerView recyclerView, MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_MOVE -> scrollTo(event.getY());
            case MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                isDragging = false;
                show();
                recyclerView.invalidate();
            }
            default -> {
            }
        }
    }

    @Override
    public void onRequestDisallowInterceptTouchEvent(boolean disallowIntercept) {}
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.components;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.util.AttributeSet;
import android.view.View;

import nl.plaatsoft.plaat2fa.R;

import org.jspecify.annotations.Nullable;

// A ring that smoothly empties while the current code is valid
public class CountdownView extends View {
    /// The code is about to change in the last seconds of its period
    public static final int WARNING_SECONDS = 5;

    private final Paint trackPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint progressPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF bounds = new RectF();
    private final int accentColor;
    private final int warningColor;
    private long periodMillis = 30_000;

    public CountdownView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        accentColor = context.getColor(R.color.accent_color);
        warningColor = context.getColor(R.color.warning_color);
        var strokeWidth = 3 * getResources().getDisplayMetrics().density;
        trackPaint.setStyle(Paint.Style.STROKE);
        trackPaint.setStrokeWidth(strokeWidth);
        trackPaint.setColor(context.getColor(R.color.loading_color));
        progressPaint.setStyle(Paint.Style.STROKE);
        progressPaint.setStrokeWidth(strokeWidth);
        progressPaint.setStrokeCap(Paint.Cap.ROUND);
    }

    public void setPeriod(int period) {
        periodMillis = Math.max(1, period) * 1000L;
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        var remaining = periodMillis - System.currentTimeMillis() % periodMillis;
        progressPaint.setColor((remaining + 999) / 1000 <= WARNING_SECONDS ? warningColor : accentColor);

        var inset = trackPaint.getStrokeWidth() / 2;
        bounds.set(getPaddingLeft() + inset, getPaddingTop() + inset, getWidth() - getPaddingRight() - inset,
            getHeight() - getPaddingBottom() - inset);
        canvas.drawOval(bounds, trackPaint);
        canvas.drawArc(bounds, -90, 360f * remaining / periodMillis, false, progressPaint);

        // Draw again next frame, this stops by itself when the ring isn't drawn anymore
        postInvalidateOnAnimation();
    }
}

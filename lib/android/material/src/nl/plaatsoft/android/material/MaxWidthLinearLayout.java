/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.content.Context;
import android.util.AttributeSet;
import android.widget.LinearLayout;

import org.jspecify.annotations.Nullable;

/// A linear layout that including its margins doesn't get wider than is readable on large screens. It limits itself
/// when it is measured, so it also adapts in activities that handle configuration changes themselves
public class MaxWidthLinearLayout extends LinearLayout {
    private final int maxWidth;

    public MaxWidthLinearLayout(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        maxWidth = context.getResources().getDimensionPixelSize(R.dimen.m3_content_max_width);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        var params = (MarginLayoutParams)getLayoutParams();
        var width = Math.min(MeasureSpec.getSize(widthMeasureSpec), maxWidth - params.leftMargin - params.rightMargin);
        super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.getMode(widthMeasureSpec)), heightMeasureSpec);
    }
}

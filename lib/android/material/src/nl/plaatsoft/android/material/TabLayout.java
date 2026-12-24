/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import java.util.Objects;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

// A row of tabs with an indicator that follows the swipes of a pager, its children are the tabs
public class TabLayout extends LinearLayout {
    public static interface OnTabSelectedListener {
        void onTabSelected(int position);
    }

    private final Drawable indicator;
    private @Nullable OnTabSelectedListener onTabSelectedListener;
    private int position;
    private float positionOffset;

    public TabLayout(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        indicator = Objects.requireNonNull(context.getDrawable(R.drawable.m3_tabs_rounded_line_indicator));
    }

    @Override
    protected void onFinishInflate() {
        super.onFinishInflate();
        for (var i = 0; i < getChildCount(); i++) {
            var tabPosition = i;
            getChildAt(i).setOnClickListener(v -> {
                if (onTabSelectedListener != null)
                    onTabSelectedListener.onTabSelected(tabPosition);
            });
        }
        setScrollPosition(0, 0);
    }

    // The listener is called for clicks by the user and selects the tab itself
    public void setOnTabSelectedListener(OnTabSelectedListener onTabSelectedListener) {
        this.onTabSelectedListener = onTabSelectedListener;
    }

    // Select a tab, with the fraction of the swipe to the next one
    public void setScrollPosition(int position, float positionOffset) {
        this.position = position;
        this.positionOffset = positionOffset;
        for (var i = 0; i < getChildCount(); i++)
            getChildAt(i).setSelected(i == Math.round(position + positionOffset));
        invalidate();
    }

    @Override
    protected void dispatchDraw(Canvas canvas) {
        super.dispatchDraw(canvas);
        var tab = (TextView)getChildAt(position);
        var nextTab = (TextView)getChildAt(Math.min(position + 1, getChildCount() - 1));
        var center = interpolate(getCenter(tab), getCenter(nextTab));
        var width = interpolate(getTextWidth(tab), getTextWidth(nextTab));
        indicator.setBounds((int)(center - width / 2), getHeight() - indicator.getIntrinsicHeight(),
            (int)(center + width / 2), getHeight());
        indicator.draw(canvas);
    }

    private float interpolate(float start, float end) {
        return start + (end - start) * positionOffset;
    }

    private static float getCenter(View tab) {
        return (tab.getLeft() + tab.getRight()) / 2f;
    }

    private static float getTextWidth(TextView tab) {
        return Objects.requireNonNull(tab.getLayout()).getLineWidth(0);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.WindowInsets;
import android.widget.LinearLayout;
import androidx.core.view.WindowInsetsCompat;

import org.jspecify.annotations.Nullable;

// An app bar that extends behind the status bar and changes color while the content next to it is scrolled
public class AppBarLayout extends LinearLayout {
    private final ViewTreeObserver.OnPreDrawListener preDrawListener = this::updateLifted;

    public AppBarLayout(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
    }

    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets windowInsets) {
        var insets = WindowInsetsCompat.toWindowInsetsCompat(windowInsets)
                         .getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        setPadding(getPaddingLeft(), insets.top, getPaddingRight(), getPaddingBottom());
        return windowInsets;
    }

    // The status bar comes on top of the height of the layout params
    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.EXACTLY)
            heightMeasureSpec = MeasureSpec.makeMeasureSpec(
                MeasureSpec.getSize(heightMeasureSpec) + getPaddingTop(), MeasureSpec.EXACTLY);
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        getViewTreeObserver().addOnPreDrawListener(preDrawListener);
    }

    @Override
    protected void onDetachedFromWindow() {
        getViewTreeObserver().removeOnPreDrawListener(preDrawListener);
        super.onDetachedFromWindow();
    }

    private boolean updateLifted() {
        setActivated(isScrolled((View)getParent()));
        return true;
    }

    private static boolean isScrolled(View view) {
        if (view.getVisibility() != VISIBLE)
            return false;
        if (view.canScrollVertically(-1))
            return true;
        if (view instanceof ViewGroup group) {
            for (var i = 0; i < group.getChildCount(); i++) {
                var child = group.getChildAt(i);
                // The other pages of a pager are next to the visible one
                var isInside =
                    child.getLeft() < group.getScrollX() + group.getWidth() && child.getRight() > group.getScrollX();
                if (isInside && isScrolled(child))
                    return true;
            }
        }
        return false;
    }
}

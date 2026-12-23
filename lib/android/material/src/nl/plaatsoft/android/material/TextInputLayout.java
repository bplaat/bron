/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.content.Context;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.AttributeSet;
import android.view.LayoutInflater;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

// Wraps an EditText, or a read only TextView as dropdown, and floats the `android:hint` as label above its text
public class TextInputLayout extends FrameLayout {
    private static final int ANIMATION_DURATION = 150;
    private static final float FLOATING_SCALE = 0.75f;

    private final TextView label;
    private final float floatingOffset;
    private boolean isFloating;

    @SuppressWarnings("this-escape")
    public TextInputLayout(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        var attributes = context.obtainStyledAttributes(attrs, R.styleable.TextInputLayout);
        label = (TextView)LayoutInflater.from(context).inflate(
            attributes.getResourceId(R.styleable.TextInputLayout_labelLayout, R.layout.m3_text_input_label), this,
            false);
        label.setText(attributes.getText(R.styleable.TextInputLayout_android_hint));
        label.setPivotX(0);
        label.setPivotY(0);
        label.animate().setDuration(ANIMATION_DURATION).setInterpolator(new PathInterpolator(0.2f, 0, 0, 1));
        var floatingTop = attributes.getDimension(R.styleable.TextInputLayout_labelFloatingTop,
            getResources().getDimension(R.dimen.m3_text_input_label_floating_top));
        floatingOffset = getPaddingTop() + ((MarginLayoutParams)label.getLayoutParams()).topMargin - floatingTop;
        attributes.recycle();
    }

    @Override
    protected void onFinishInflate() {
        super.onFinishInflate();
        var input = (TextView)getChildAt(0);
        label.setLabelFor(input.getId());
        addView(label);

        input.setOnFocusChangeListener((view, hasFocus) -> updateLabel(input));
        input.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                updateLabel(input);
            }
        });
        updateLabel(input);
    }

    // Animate the label when the user moves the focus, but not while the window is still opening
    private void updateLabel(TextView input) {
        label.setActivated(input.isFocused());
        var shouldFloat = input.isFocused() || input.length() > 0;
        if (shouldFloat == isFloating)
            return;
        isFloating = shouldFloat;

        var scale = isFloating ? FLOATING_SCALE : 1;
        var translationY = isFloating ? -floatingOffset : 0;
        label.animate().cancel();
        if (isLaidOut() && hasWindowFocus()) {
            label.animate().scaleX(scale).scaleY(scale).translationY(translationY);
        } else {
            label.setScaleX(scale);
            label.setScaleY(scale);
            label.setTranslationY(translationY);
        }
    }
}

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
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

// Wraps an EditText and floats the `android:hint` as label above its text
public class TextInputLayout extends FrameLayout {
    private static final int ANIMATION_DURATION = 150;
    private static final float FLOATING_SCALE = 0.75f;

    private final TextView label;
    private final float floatingOffset;

    @SuppressWarnings("this-escape")
    public TextInputLayout(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        label = (TextView)LayoutInflater.from(context).inflate(R.layout.m3_text_input_label, this, false);
        label.setPivotX(0);
        label.setPivotY(0);
        floatingOffset = getResources().getDimension(R.dimen.m3_text_input_label_floating_offset);

        var attributes = context.obtainStyledAttributes(attrs, R.styleable.TextInputLayout);
        label.setText(attributes.getText(R.styleable.TextInputLayout_android_hint));
        attributes.recycle();
    }

    @Override
    protected void onFinishInflate() {
        super.onFinishInflate();
        var editText = (EditText)getChildAt(0);
        label.setLabelFor(editText.getId());
        addView(label);

        editText.setOnFocusChangeListener((view, hasFocus) -> updateLabel(editText, ANIMATION_DURATION));
        editText.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                updateLabel(editText, ANIMATION_DURATION);
            }
        });
        updateLabel(editText, 0);
    }

    private void updateLabel(EditText editText, int duration) {
        var isFloating = editText.isFocused() || editText.length() > 0;
        var scale = isFloating ? FLOATING_SCALE : 1;
        label.setActivated(editText.isFocused());
        label.animate()
            .scaleX(scale)
            .scaleY(scale)
            .translationY(isFloating ? -floatingOffset : 0)
            .setDuration(duration);
    }
}

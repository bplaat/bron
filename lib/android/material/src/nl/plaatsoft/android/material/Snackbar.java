/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.os.Build;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityManager;
import android.widget.TextView;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

// A short message with an optional action at the bottom of the window
public class Snackbar {
    public static final int LENGTH_SHORT = 4000;
    public static final int LENGTH_LONG = 7000;

    private static final int ANIMATION_DURATION = 150;

    private final ViewGroup parent;
    private final View view;
    private final int duration;

    private Snackbar(ViewGroup parent, CharSequence text, int duration) {
        this.parent = parent;
        this.duration = duration;
        view = LayoutInflater.from(parent.getContext()).inflate(R.layout.m3_snackbar, parent, false);
        ((TextView)view.findViewById(R.id.m3_snackbar_text)).setText(text);
        ViewCompat.setOnApplyWindowInsetsListener(view, (v, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.ime());
            v.setPadding(0, 0, 0, insets.bottom);
            return windowInsets;
        });
    }

    // Create a snackbar in the window of the view, the duration is in milliseconds
    public static Snackbar make(View view, int textId, int duration) {
        return make(view, view.getContext().getString(textId), duration);
    }

    // Create a snackbar with a text in the window of the view, the duration is in milliseconds
    public static Snackbar make(View view, CharSequence text, int duration) {
        return new Snackbar(view.getRootView().findViewById(android.R.id.content), text, duration);
    }

    public Snackbar setAction(int textId, View.OnClickListener listener) {
        var action = (TextView)view.findViewById(R.id.m3_snackbar_action);
        action.setText(textId);
        action.setVisibility(View.VISIBLE);
        action.setOnClickListener(v -> {
            dismiss();
            listener.onClick(v);
        });
        return this;
    }

    public void show() {
        // Only one snackbar is visible at a time
        var previousView = parent.findViewById(R.id.m3_snackbar);
        if (previousView != null)
            parent.removeView(previousView);

        parent.addView(view);
        ViewCompat.requestApplyInsets(view);
        view.setAlpha(0);
        view.animate().alpha(1).setDuration(ANIMATION_DURATION);
        view.postDelayed(this::dismiss, getRecommendedDuration());
    }

    public void dismiss() {
        view.animate().alpha(0).setDuration(ANIMATION_DURATION).withEndAction(() -> parent.removeView(view));
    }

    // Users can ask for more time to take action in the accessibility settings
    private int getRecommendedDuration() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q
            ? parent.getContext()
                  .getSystemService(AccessibilityManager.class)
                  .getRecommendedTimeoutMillis(
                      duration, AccessibilityManager.FLAG_CONTENT_TEXT | AccessibilityManager.FLAG_CONTENT_CONTROLS)
            : duration;
    }
}

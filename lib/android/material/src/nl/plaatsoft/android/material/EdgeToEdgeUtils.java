/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.view.ViewGroup;
import android.view.Window;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

import org.jspecify.annotations.Nullable;

/// Helpers for windows that draw behind the system bars
public class EdgeToEdgeUtils {
    private EdgeToEdgeUtils() {}

    /// Keep the content of the window clear of the system bars, display cutout and keyboard. The scroll views scroll
    /// behind the navigation bar, pass null to only draw behind it. The top inset is left to the AppBarLayout
    public static void applyWindowInsets(Window window, @Nullable ViewGroup... scrollViews) {
        ViewCompat.setOnApplyWindowInsetsListener(window.getDecorView(), (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars()
                | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime());
            view.setPadding(insets.left, 0, insets.right, scrollViews.length > 0 ? 0 : insets.bottom);
            for (var scrollView : scrollViews) {
                if (scrollView != null) {
                    scrollView.setClipToPadding(false);
                    scrollView.setPaddingRelative(0, 0, 0, insets.bottom);
                }
            }
            return windowInsets;
        });
    }
}

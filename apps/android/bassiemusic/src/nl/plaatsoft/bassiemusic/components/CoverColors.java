/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.function.Consumer;

import android.animation.ArgbEvaluator;
import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import androidx.core.graphics.ColorUtils;

import nl.plaatsoft.bassiemusic.R;

/** The theme colors with the main hue of a cover, for the parts of the screen that belong to that cover */
public record CoverColors(int surface, int container, int accent) {
    private static final int SAMPLE_SIZE = 16;
    private static final int ANIMATION_DURATION = 500;

    /** The colors of the theme, for music without a cover */
    public static CoverColors of(Context context) {
        return new CoverColors(context.getColor(R.color.surface_color), context.getColor(R.color.selected_color),
            context.getColor(R.color.accent_color));
    }

    /** The average color in the CIELAB color space, where the colorful pixels count more than the grey ones */
    public static CoverColors of(Context context, Bitmap cover) {
        var pixels = new int[SAMPLE_SIZE * SAMPLE_SIZE];
        Bitmap.createScaledBitmap(cover, SAMPLE_SIZE, SAMPLE_SIZE, true)
            .getPixels(pixels, 0, SAMPLE_SIZE, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
        var lab = new double[3];
        double a = 0, b = 0, weights = 0;
        for (var pixel : pixels) {
            ColorUtils.colorToLAB(pixel, lab);
            var weight = Math.hypot(lab[1], lab[2]);
            a += lab[1] * weight;
            b += lab[2] * weight;
            weights += weight;
        }
        if (weights > 0) {
            a /= weights;
            b /= weights;
        }

        var uiMode = context.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return uiMode == Configuration.UI_MODE_NIGHT_YES
            ? new CoverColors(color(17, a, b, 16), color(30, a, b, 28), color(78, a, b, 40))
            : new CoverColors(color(93, a, b, 10), color(84, a, b, 20), color(42, a, b, 50));
    }

    private static int color(double lightness, double a, double b, double maxChroma) {
        var scale = Math.min(1, maxChroma / Math.max(1, Math.hypot(a, b)));
        return ColorUtils.LABToColor(lightness, a * scale, b * scale);
    }

    /** Fades from these colors to other ones */
    public ValueAnimator fadeTo(CoverColors colors, Consumer<CoverColors> onUpdate) {
        var evaluator = new ArgbEvaluator();
        var animator = ValueAnimator.ofFloat(0, 1).setDuration(ANIMATION_DURATION);
        animator.addUpdateListener(animation -> {
            var fraction = animation.getAnimatedFraction();
            onUpdate.accept(new CoverColors((int)evaluator.evaluate(fraction, surface, colors.surface),
                (int)evaluator.evaluate(fraction, container, colors.container),
                (int)evaluator.evaluate(fraction, accent, colors.accent)));
        });
        animator.start();
        return animator;
    }
}

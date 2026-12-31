/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.components;

import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Context;
import android.graphics.drawable.GradientDrawable;
import android.view.LayoutInflater;
import android.widget.HorizontalScrollView;
import android.widget.ImageButton;
import android.widget.LinearLayout;

import nl.bplaat.plaatnotes.R;

// The colors of notes, the same as the web app
public class NoteColors {
    public static final String DEFAULT = "default";
    private static final String[] NAMES = {
        DEFAULT, "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink", "brown", "gray"};
    private static final int[] COLORS = {R.color.background_color, R.color.note_red_color, R.color.note_orange_color,
        R.color.note_yellow_color, R.color.note_green_color, R.color.note_teal_color, R.color.note_blue_color,
        R.color.note_purple_color, R.color.note_pink_color, R.color.note_brown_color, R.color.note_gray_color};
    private static final int[] LABELS = {R.string.color_default, R.string.color_red, R.string.color_orange,
        R.string.color_yellow, R.string.color_green, R.string.color_teal, R.string.color_blue, R.string.color_purple,
        R.string.color_pink, R.string.color_brown, R.string.color_gray};

    private NoteColors() {}

    public static int getColor(Context context, String name) {
        for (var i = 0; i < NAMES.length; i++) {
            if (NAMES[i].equals(name))
                return context.getColor(COLORS[i]);
        }
        return context.getColor(R.color.background_color);
    }

    // A rounded background in the color of the note, the default color gets an outline like in Google Keep
    public static GradientDrawable createBackground(Context context, String name, float radius) {
        var density = context.getResources().getDisplayMetrics().density;
        var drawable = new GradientDrawable();
        drawable.setCornerRadius(radius * density);
        drawable.setColor(getColor(context, name));
        if (name.equals(DEFAULT))
            drawable.setStroke((int)density, context.getColor(R.color.outline_variant_color));
        return drawable;
    }

    // A dialog with a row of colors, the chosen color is passed on
    public static void showPicker(Context context, String selected, Consumer<String> onPick) {
        var swatches = (LinearLayout)LayoutInflater.from(context).inflate(R.layout.dialog_colors, null, false);
        var scroll = new HorizontalScrollView(context);
        scroll.addView(swatches);
        var dialog = new AlertDialog.Builder(context).setTitle(R.string.note_color_button).setView(scroll).create();
        for (var i = 0; i < NAMES.length; i++) {
            var name = NAMES[i];
            var swatch = (ImageButton)LayoutInflater.from(context).inflate(R.layout.item_color, swatches, false);
            swatch.setBackground(createBackground(context, name, 22));
            if (name.equals(DEFAULT)) {
                ((GradientDrawable)swatch.getBackground())
                    .setStroke((int)(2 * context.getResources().getDisplayMetrics().density),
                        context.getColor(R.color.outline_color));
            }
            swatch.setImageResource(name.equals(selected) ? R.drawable.ic_check : 0);
            swatch.setContentDescription(context.getString(LABELS[i]));
            swatch.setTooltipText(context.getString(LABELS[i]));
            swatch.setOnClickListener(view -> {
                dialog.dismiss();
                if (!name.equals(selected))
                    onPick.accept(name);
            });
            swatches.addView(swatch);
        }
        dialog.show();
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;

import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.ZonedDateTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

import android.content.Context;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.PopupMenu;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.drankcounter.R;
import nl.plaatsoft.drankcounter.Settings;
import nl.plaatsoft.drankcounter.models.Drink;

import org.jspecify.annotations.Nullable;

/// The drinks grouped by day under a section label
public class DrinkAdapter extends ItemAdapter<DrinkAdapter.Row> {
    /// A day section label or a drink
    public static record Row(String label, @Nullable Drink drink) {}

    private final DateTimeFormatter dayDisplayFormat;
    private final String todayLabel;
    private final String yesterdayLabel;

    private final Context context;
    private final Locale locale;
    private final Consumer<Drink> onDeleteDrink;

    public DrinkAdapter(Context context, Consumer<Drink> onDeleteDrink) {
        super(row -> row.drink() != null ? "drink:" + row.drink().id() : "day:" + row.label());
        this.context = context;
        this.locale = getLocaleFromSettings(new Settings(context));
        this.onDeleteDrink = onDeleteDrink;
        dayDisplayFormat = DateTimeFormatter.ofPattern("d MMMM", locale);
        todayLabel = context.getString(R.string.day_header_today);
        yesterdayLabel = context.getString(R.string.day_header_yesterday);
    }

    @Override
    protected int viewType(Row row) {
        return row.drink() != null ? 1 : 0;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Row> row) {
        var inflater = LayoutInflater.from(context);
        var drink = row.peek().drink();
        if (drink == null) {
            var view = inflater.inflate(R.layout.item_drink_section_header, parent, false);
            text(view.findViewById(R.id.drink_section_label), () -> row.get().label());
            return view;
        }

        var timeFormat = DateTimeFormatter.ofPattern("HH:mm", locale);
        var view = inflater.inflate(R.layout.item_drink, parent, false);
        bind(view.<ImageView>findViewById(R.id.drink_icon), ImageView::setImageResource,
            () -> getIconResource(drinkOf(row.get()).type()));
        text(view.findViewById(R.id.drink_type), () -> getTypeString(context, drinkOf(row.get()).type()));
        text(view.findViewById(R.id.drink_datetime), () -> timeFormat.format(createdAt(drinkOf(row.get()))));
        view.findViewById(R.id.drink_menu_button).setOnClickListener(button -> {
            var menu = new PopupMenu(context, button, Gravity.END);
            menu.getMenuInflater().inflate(R.menu.item_drink_options, menu.getMenu());
            menu.setOnMenuItemClickListener(item -> {
                if (item.getItemId() == R.id.menu_item_drink_delete) {
                    onDeleteDrink.accept(drinkOf(row.peek()));
                    return true;
                }
                return false;
            });
            menu.show();
        });
        return view;
    }

    private static Locale getLocaleFromSettings(Settings settings) {
        return switch (settings.getLanguage()) {
            case Settings.LANGUAGE_ENGLISH -> Locale.forLanguageTag("en");
            case Settings.LANGUAGE_DUTCH -> Locale.forLanguageTag("nl");
            default -> Locale.getDefault();
        };
    }

    // A row of the drink view type always has a drink
    private static Drink drinkOf(Row row) {
        var drink = row.drink();
        if (drink == null)
            throw new IllegalStateException("Row without a drink");
        return drink;
    }

    private static ZonedDateTime createdAt(Drink drink) {
        return Instant.ofEpochSecond(drink.createdAt()).atZone(ZoneId.systemDefault());
    }

    private static int getIconResource(int type) {
        return switch (type) {
            case Drink.TYPE_BEER -> R.drawable.ic_glass_mug;
            case Drink.TYPE_WINE -> R.drawable.ic_glass_wine;
            case Drink.TYPE_LIQUEUR -> R.drawable.ic_cup;
            default -> 0;
        };
    }

    private static String getTypeString(Context context, int type) {
        return switch (type) {
            case Drink.TYPE_BEER -> context.getString(R.string.drink_type_beer);
            case Drink.TYPE_WINE -> context.getString(R.string.drink_type_wine);
            case Drink.TYPE_LIQUEUR -> context.getString(R.string.drink_type_liqueur);
            default -> "Unknown";
        };
    }

    public void setDrinks(List<Drink> drinks) {
        var today = LocalDate.now(ZoneId.systemDefault());
        var yesterday = today.minusDays(1);
        var rows = new ArrayList<Row>();
        LocalDate lastDay = null;
        for (var drink : drinks) {
            var day = createdAt(drink).toLocalDate();
            if (!day.equals(lastDay)) {
                var label = day.equals(today) ? todayLabel
                    : day.equals(yesterday)   ? yesterdayLabel
                                              : dayDisplayFormat.format(day);
                rows.add(new Row(label, null));
                lastDay = day;
            }
            rows.add(new Row("", drink));
        }
        submit(rows);
    }
}

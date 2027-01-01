/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.components;

import static nl.plaatsoft.android.signals.Bindings.text;

import java.util.List;
import java.util.function.IntConsumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.drankcounter.DrinkDatabaseHelper;
import nl.plaatsoft.drankcounter.R;
import nl.plaatsoft.drankcounter.models.Drink;

/// One row with the buttons that add a drink and how many of each type were drunk today
public class DrinkButtonsAdapter extends ItemAdapter<DrinkButtonsAdapter.Counts> {
    public static record Counts(int beer, int wine, int liqueur) {}

    private final IntConsumer onAddDrink;

    public DrinkButtonsAdapter(IntConsumer onAddDrink) {
        super(counts -> 0);
        this.onAddDrink = onAddDrink;
        setTodaysDrinks(List.of());
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Counts> counts) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.main_drink_header, parent, false);
        view.findViewById(R.id.main_add_beer_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_BEER));
        view.findViewById(R.id.main_add_wine_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_WINE));
        view.findViewById(R.id.main_add_liqueur_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_LIQUEUR));
        text(view.findViewById(R.id.main_beer_count), () -> String.valueOf(counts.get().beer()));
        text(view.findViewById(R.id.main_wine_count), () -> String.valueOf(counts.get().wine()));
        text(view.findViewById(R.id.main_liqueur_count), () -> String.valueOf(counts.get().liqueur()));
        return view;
    }

    public void setTodaysDrinks(List<Drink> todaysDrinks) {
        submit(List.of(new Counts(DrinkDatabaseHelper.countByType(todaysDrinks, Drink.TYPE_BEER),
            DrinkDatabaseHelper.countByType(todaysDrinks, Drink.TYPE_WINE),
            DrinkDatabaseHelper.countByType(todaysDrinks, Drink.TYPE_LIQUEUR))));
    }
}

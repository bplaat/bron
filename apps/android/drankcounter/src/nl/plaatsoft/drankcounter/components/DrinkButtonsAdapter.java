/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.components;

import java.util.List;
import java.util.function.IntConsumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.drankcounter.DrinkDatabaseHelper;
import nl.plaatsoft.drankcounter.R;
import nl.plaatsoft.drankcounter.models.Drink;

/** The row with the add drink buttons and today's counts above the drink list */
public class DrinkButtonsAdapter extends RecyclerView.Adapter<DrinkButtonsAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView beerCount;
        private final TextView wineCount;
        private final TextView liqueurCount;

        ViewHolder(View view) {
            super(view);
            beerCount = view.findViewById(R.id.main_beer_count);
            wineCount = view.findViewById(R.id.main_wine_count);
            liqueurCount = view.findViewById(R.id.main_liqueur_count);
        }
    }

    private final IntConsumer onAddDrink;
    private List<Drink> todaysDrinks = List.of();

    public DrinkButtonsAdapter(IntConsumer onAddDrink) {
        this.onAddDrink = onAddDrink;
    }

    public void setTodaysDrinks(List<Drink> todaysDrinks) {
        this.todaysDrinks = todaysDrinks;
        // The payload updates the row in place, without the change animation
        notifyItemChanged(0, todaysDrinks);
    }

    @Override
    public int getItemCount() {
        return 1;
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.main_drink_header, parent, false);
        view.findViewById(R.id.main_add_beer_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_BEER));
        view.findViewById(R.id.main_add_wine_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_WINE));
        view.findViewById(R.id.main_add_liqueur_button).setOnClickListener(v -> onAddDrink.accept(Drink.TYPE_LIQUEUR));
        return new ViewHolder(view);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        setCount(holder.beerCount, Drink.TYPE_BEER);
        setCount(holder.wineCount, Drink.TYPE_WINE);
        setCount(holder.liqueurCount, Drink.TYPE_LIQUEUR);
    }

    private void setCount(TextView view, int type) {
        view.setText(String.valueOf(DrinkDatabaseHelper.countByType(todaysDrinks, type)));
    }
}

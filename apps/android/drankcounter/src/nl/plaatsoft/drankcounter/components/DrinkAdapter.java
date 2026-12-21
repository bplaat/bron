/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.components;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Calendar;
import java.util.Date;
import java.util.List;
import java.util.Locale;

import android.content.Context;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.drankcounter.DrinkDatabaseHelper;
import nl.plaatsoft.drankcounter.R;
import nl.plaatsoft.drankcounter.Settings;
import nl.plaatsoft.drankcounter.models.Drink;

import org.jspecify.annotations.Nullable;

public class DrinkAdapter extends RecyclerView.Adapter<RecyclerView.ViewHolder> {
    private static final int VIEW_TYPE_HEADER = 0;
    private static final int VIEW_TYPE_DRINK = 1;

    public interface OnDeleteListener {
        void onDrinkDeleted();
    }

    private static class HeaderViewHolder extends RecyclerView.ViewHolder {
        private final TextView label;

        HeaderViewHolder(View view) {
            super(view);
            label = (TextView)view;
        }
    }

    private static class DrinkViewHolder extends RecyclerView.ViewHolder {
        private final ImageView icon;
        private final TextView type;
        private final TextView time;
        private final ImageButton menuButton;

        DrinkViewHolder(View view) {
            super(view);
            icon = view.findViewById(R.id.drink_icon);
            type = view.findViewById(R.id.drink_type);
            time = view.findViewById(R.id.drink_datetime);
            menuButton = view.findViewById(R.id.drink_menu_button);
        }
    }

    private final Context context;
    private final DrinkDatabaseHelper dbHelper;
    private final SimpleDateFormat dayKeyFormat;
    private final SimpleDateFormat dayDisplayFormat;
    private final SimpleDateFormat timeFormat;
    private final String todayLabel;
    private final String yesterdayLabel;
    private final List<Object> items = new ArrayList<>();
    private @Nullable OnDeleteListener onDeleteListener;

    public DrinkAdapter(Context context, DrinkDatabaseHelper dbHelper) {
        this.context = context;
        this.dbHelper = dbHelper;
        var settings = new Settings(context);
        var locale = getLocaleFromSettings(settings);
        this.dayKeyFormat = new SimpleDateFormat("yyyyMMdd", Locale.getDefault());
        this.dayDisplayFormat = new SimpleDateFormat("d MMMM", locale);
        this.timeFormat = new SimpleDateFormat("HH:mm", locale);
        this.todayLabel = context.getString(R.string.day_header_today);
        this.yesterdayLabel = context.getString(R.string.day_header_yesterday);
    }

    private Locale getLocaleFromSettings(Settings settings) {
        return switch (settings.getLanguage()) {
            case Settings.LANGUAGE_ENGLISH -> Locale.forLanguageTag("en");
            case Settings.LANGUAGE_DUTCH -> Locale.forLanguageTag("nl");
            default -> Locale.getDefault();
        };
    }

    public void setOnDeleteListener(OnDeleteListener listener) {
        this.onDeleteListener = listener;
    }

    public void setDrinks(List<Drink> drinks) {
        items.clear();
        var today = dayKeyFormat.format(new Date());
        var cal = Calendar.getInstance();
        cal.add(Calendar.DAY_OF_YEAR, -1);
        var yesterday = dayKeyFormat.format(cal.getTime());

        String lastDayKey = null;
        for (var drink : drinks) {
            var date = new Date(drink.createdAt() * 1000);
            var dayKey = dayKeyFormat.format(date);
            if (!dayKey.equals(lastDayKey)) {
                if (dayKey.equals(today)) {
                    items.add(todayLabel);
                } else if (dayKey.equals(yesterday)) {
                    items.add(yesterdayLabel);
                } else {
                    items.add(dayDisplayFormat.format(date));
                }
                lastDayKey = dayKey;
            }
            items.add(drink);
        }
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return items.size();
    }

    @Override
    public int getItemViewType(int position) {
        return items.get(position) instanceof Drink ? VIEW_TYPE_DRINK : VIEW_TYPE_HEADER;
    }

    private int getIconResource(int type) {
        return switch (type) {
            case Drink.TYPE_BEER -> R.drawable.ic_glass_mug;
            case Drink.TYPE_WINE -> R.drawable.ic_glass_wine;
            case Drink.TYPE_LIQUEUR -> R.drawable.ic_cup;
            default -> 0;
        };
    }

    private String getTypeString(int type) {
        return switch (type) {
            case Drink.TYPE_BEER -> context.getString(R.string.drink_type_beer);
            case Drink.TYPE_WINE -> context.getString(R.string.drink_type_wine);
            case Drink.TYPE_LIQUEUR -> context.getString(R.string.drink_type_liqueur);
            default -> "Unknown";
        };
    }

    @Override
    public RecyclerView.ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var inflater = LayoutInflater.from(context);
        return viewType == VIEW_TYPE_HEADER
            ? new HeaderViewHolder(inflater.inflate(R.layout.item_drink_section_header, parent, false))
            : new DrinkViewHolder(inflater.inflate(R.layout.item_drink, parent, false));
    }

    @Override
    public void onBindViewHolder(RecyclerView.ViewHolder holder, int position) {
        var item = items.get(position);
        if (holder instanceof HeaderViewHolder headerHolder)
            headerHolder.label.setText((String)item);
        if (holder instanceof DrinkViewHolder drinkHolder)
            bindDrink(drinkHolder, (Drink)item);
    }

    private void bindDrink(DrinkViewHolder drinkHolder, Drink drink) {
        drinkHolder.icon.setImageResource(getIconResource(drink.type()));
        drinkHolder.type.setText(getTypeString(drink.type()));
        drinkHolder.time.setText(timeFormat.format(new Date(drink.createdAt() * 1000)));
        drinkHolder.menuButton.setOnClickListener(view -> {
            var menu = new PopupMenu(context, view, Gravity.END);
            menu.getMenuInflater().inflate(R.menu.item_drink_options, menu.getMenu());
            menu.setOnMenuItemClickListener(item -> {
                if (item.getItemId() == R.id.menu_item_drink_delete) {
                    dbHelper.deleteDrink(drink.id());
                    if (onDeleteListener != null) {
                        onDeleteListener.onDrinkDeleted();
                    }
                    return true;
                }
                return false;
            });
            menu.show();
        });
    }
}

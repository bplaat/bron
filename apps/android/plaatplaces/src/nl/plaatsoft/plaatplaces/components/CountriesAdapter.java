/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;

import java.util.ArrayList;
import java.util.function.Consumer;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.Stats;
import nl.plaatsoft.plaatplaces.models.Place;

/// The countries with their status, filtered by status and a search query
public class CountriesAdapter extends ItemAdapter<CountriesAdapter.Row> {
    public static final int FILTER_ALL = -1;

    /// A country with the details and status it shows
    public static record Row(MapData.Country country, String details, int status) {}

    private final Context context;
    private final MapData data;
    private final Places places;

    private final MapRenderer renderer;
    private final String[] statuses;
    private final Consumer<MapData.Country> onCountryClick;

    public CountriesAdapter(Context context, MapData data, Places places, Consumer<MapData.Country> onCountryClick) {
        super(row -> row.country().code());
        this.renderer = new MapRenderer(context);
        this.statuses = context.getResources().getStringArray(R.array.statuses);
        this.onCountryClick = onCountryClick;
        this.context = context;
        this.data = data;
        this.places = places;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Row> row) {
        var view = LayoutInflater.from(context).inflate(R.layout.item_place, parent, false);
        text(view.findViewById(R.id.place_flag), () -> row.get().country().flag());
        text(view.findViewById(R.id.place_name), () -> row.get().country().name(context));
        text(view.findViewById(R.id.place_details), () -> row.get().details());
        TextView status = view.findViewById(R.id.place_status);
        visible(status, () -> row.get().status() != Place.STATUS_NONE);
        text(status, () -> statuses[row.get().status()]);
        bind(status, (target, color) -> {
            target.setBackgroundTintList(ColorStateList.valueOf(color));
            target.setTextColor(Color.luminance(color) > 0.2f ? 0xff231a12 : 0xffffffff);
        }, () -> renderer.statusColor(row.get().status()));
        view.setOnClickListener(v -> onCountryClick.accept(row.peek().country()));
        return view;
    }

    /// Shows the countries with the status of the filter whose name contains the query
    public void update(String query, int filter) {
        var continents = context.getResources().getStringArray(R.array.continents);
        var rows = new ArrayList<Row>();
        for (var country : data.searchCountries(context, query)) {
            var status = places.getStatus(Place.TYPE_COUNTRY, country.code());
            if (filter != FILTER_ALL && status != filter)
                continue;
            var details = continents[Stats.continentIndex(country.continent())];
            var regions = data.getRegions(country.code());
            if (!regions.isEmpty()) {
                details = context.getString(R.string.places_details, details,
                    Stats.visitedRegions(data, places, country.code()), regions.size());
            }
            rows.add(new Row(country, details, status));
        }
        submit(rows);
    }
}

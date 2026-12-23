/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatplaces.components;

import java.text.Collator;
import java.text.Normalizer;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

import android.annotation.SuppressLint;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.plaatplaces.MapData;
import nl.bplaat.plaatplaces.MapRenderer;
import nl.bplaat.plaatplaces.Places;
import nl.bplaat.plaatplaces.R;
import nl.bplaat.plaatplaces.Stats;
import nl.bplaat.plaatplaces.models.Place;

/// The countries with their status, filtered by status and a search query
public class CountriesAdapter extends RecyclerView.Adapter<CountriesAdapter.ViewHolder> {
    public static final int FILTER_ALL = -1;

    public interface OnCountryClickListener {
        void onCountryClick(MapData.Country country);
    }

    public static class ViewHolder extends RecyclerView.ViewHolder {
        final TextView flag;
        final TextView name;
        final TextView details;
        final TextView status;

        ViewHolder(View view) {
            super(view);
            flag = view.findViewById(R.id.place_flag);
            name = view.findViewById(R.id.place_name);
            details = view.findViewById(R.id.place_details);
            status = view.findViewById(R.id.place_status);
        }
    }

    private final Context context;
    private final MapData data;
    private final Places places;
    private final MapRenderer renderer;
    private final OnCountryClickListener listener;
    private final String[] continents;
    private final String[] statuses;
    private List<MapData.Country> countries = new ArrayList<>();

    public CountriesAdapter(Context context, MapData data, Places places, OnCountryClickListener listener) {
        this.context = context;
        this.data = data;
        this.places = places;
        this.listener = listener;
        renderer = new MapRenderer(context);
        continents = context.getResources().getStringArray(R.array.continents);
        statuses = context.getResources().getStringArray(R.array.statuses);
    }

    /// Shows the countries with the status of the filter whose name contains the query
    @SuppressLint("NotifyDataSetChanged")
    public void update(String query, int filter) {
        var search = normalize(query);
        var filtered = new ArrayList<MapData.Country>();
        for (var country : data.countries) {
            var status = places.getStatus(Place.TYPE_COUNTRY, country.code());
            if (filter != FILTER_ALL && status != filter)
                continue;
            if (!search.isEmpty() && !normalize(country.name(context)).contains(search)
                && !normalize(country.nameEn()).contains(search))
                continue;
            filtered.add(country);
        }
        var collator = Collator.getInstance();
        filtered.sort((a, b) -> collator.compare(a.name(context), b.name(context)));
        countries = filtered;
        notifyDataSetChanged();
    }

    /// Lower case without accents, so "cote" finds Côte d'Ivoire
    private static String normalize(String text) {
        return Normalizer.normalize(text, Normalizer.Form.NFD).replaceAll("\\p{M}", "").toLowerCase(Locale.ROOT);
    }

    @Override
    public int getItemCount() {
        return countries.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_place, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var country = countries.get(position);
        holder.flag.setText(country.flag());
        holder.name.setText(country.name(context));

        var details = continents[Stats.continentIndex(country.continent())];
        var regions = data.getRegions(country.code());
        if (!regions.isEmpty()) {
            details = context.getString(
                R.string.places_details, details, Stats.visitedRegions(data, places, country.code()), regions.size());
        }
        holder.details.setText(details);

        var status = places.getStatus(Place.TYPE_COUNTRY, country.code());
        holder.status.setVisibility(status != Place.STATUS_NONE ? View.VISIBLE : View.GONE);
        holder.status.setText(statuses[status]);
        var color = renderer.statusColor(status);
        holder.status.setBackgroundTintList(ColorStateList.valueOf(color));
        holder.status.setTextColor(Color.luminance(color) > 0.2f ? 0xff231a12 : 0xffffffff);
        holder.itemView.setOnClickListener(view -> listener.onCountryClick(country));
    }
}

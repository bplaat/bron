/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import java.text.Collator;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import android.content.Context;
import android.content.res.ColorStateList;
import android.os.Handler;
import android.os.Looper;
import android.util.AttributeSet;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import nl.plaatsoft.android.material.MaxWidthLinearLayout;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.ShareImage;
import nl.plaatsoft.plaatplaces.Stats;
import nl.plaatsoft.plaatplaces.models.Place;

import org.jspecify.annotations.Nullable;

/// The passport page with the travel stats of the selected profile
public class PassportView extends MaxWidthLinearLayout {
    // The visited countries needed for each traveler level
    private static final int[] LEVELS = {0, 1, 5, 15, 30, 50, 100};
    private static final int MAP_WIDTH = 1000;
    private static final int MAP_HEIGHT = 480;

    private record Tile(int icon, String value, int label, int color) {}

    private static final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final Handler handler = new Handler(Looper.getMainLooper());
    private int mapRequest = 0;

    public PassportView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
    }

    public void update(MapData data, Places places, Stats stats) {
        var context = getContext();
        var collator = Collator.getInstance();

        // Hero
        ((TextView)findViewById(R.id.passport_profile_label)).setText(places.getProfile().name());
        ((TextView)findViewById(R.id.passport_countries_label)).setText(String.valueOf(stats.countries()));
        ((TextView)findViewById(R.id.passport_countries_of_label))
            .setText(context.getString(R.string.passport_countries_of_label, stats.countriesTotal()));
        ProgressBar countriesProgress = findViewById(R.id.passport_countries_progress);
        countriesProgress.setMax(stats.countriesTotal());
        countriesProgress.setProgress(stats.countries());
        ((TextView)findViewById(R.id.passport_world_label))
            .setText(
                context.getString(R.string.passport_world_percent_label, String.format("%.1f", stats.worldPercent())));

        // Traveler level
        var levels = context.getResources().getStringArray(R.array.passport_levels);
        var levelEmojis = context.getResources().getStringArray(R.array.passport_level_emojis);
        var level = 0;
        while (level + 1 < LEVELS.length && stats.countries() >= LEVELS[level + 1])
            level++;
        ((TextView)findViewById(R.id.passport_level_label)).setText(levelEmojis[level] + "  " + levels[level]);
        TextView nextLevelLabel = findViewById(R.id.passport_next_level_label);
        if (level + 1 < LEVELS.length) {
            var missing = LEVELS[level + 1] - stats.countries();
            nextLevelLabel.setText(context.getResources().getQuantityString(R.plurals.passport_next_level_label,
                missing, missing, levelEmojis[level + 1] + " " + levels[level + 1]));
        }
        nextLevelLabel.setVisibility(level + 1 < LEVELS.length ? View.VISIBLE : View.GONE);

        // Map, drawn in the background with the colors of now
        var request = ++mapRequest;
        var style = new MapRenderer(context).snapshotStyle(data, places);
        var area = ShareImage.visitedArea(data, places, (float)MAP_WIDTH / MAP_HEIGHT);
        executor.execute(() -> {
            var map = ShareImage.renderMap(context, data, style, area, MAP_WIDTH, MAP_HEIGHT);
            handler.post(() -> {
                if (request == mapRequest)
                    ((ImageView)findViewById(R.id.passport_map)).setImageBitmap(map);
            });
        });

        // Tiles
        var tiles = new ArrayList<Tile>();
        if (stats.continents() > 0) {
            tiles.add(
                new Tile(R.string.passport_continents_emoji, stats.continents() + " / " + MapData.CONTINENTS.size(),
                    R.string.passport_continents_label, R.color.tile_sky_color));
        }
        if (stats.territories() > 0) {
            tiles.add(
                new Tile(R.string.passport_territories_emoji, stats.territories() + " / " + stats.territoriesTotal(),
                    R.string.passport_territories_label, R.color.tile_amber_color));
        }
        addTile(tiles, R.string.passport_regions_emoji, stats.regions(), R.string.passport_regions_label,
            R.color.tile_orange_color);
        addTile(tiles, R.string.passport_cities_emoji, stats.cities(), R.string.passport_cities_label,
            R.color.tile_rose_color);
        addTile(tiles, R.string.passport_airports_emoji, stats.airports(), R.string.passport_airports_label,
            R.color.tile_sky_color);
        addTile(tiles, R.string.passport_lived_emoji, stats.lived(), R.string.passport_lived_label,
            R.color.tile_amber_color);
        addTile(tiles, R.string.passport_trips_emoji, stats.trips(), R.string.passport_trips_label,
            R.color.tile_rose_color);
        addTile(
            tiles, R.string.passport_days_emoji, stats.days(), R.string.passport_days_label, R.color.tile_orange_color);
        LinearLayout tilesList = findViewById(R.id.passport_tiles);
        tilesList.removeAllViews();
        var inflater = LayoutInflater.from(context);
        // Three tiles in a row, but two when that fills the rows better
        var columns = tiles.size() == 4 || tiles.size() == 2 ? 2 : 3;
        LinearLayout row = null;
        for (var tile : tiles) {
            if (row == null || row.getChildCount() == columns) {
                row = (LinearLayout)inflater.inflate(R.layout.item_passport_row, tilesList, false);
                tilesList.addView(row);
            }
            var view = inflater.inflate(R.layout.item_stat, row, false);
            view.setBackgroundTintList(ColorStateList.valueOf(context.getColor(tile.color())));
            ((TextView)view.findViewById(R.id.stat_icon)).setText(tile.icon());
            ((TextView)view.findViewById(R.id.stat_value)).setText(tile.value());
            ((TextView)view.findViewById(R.id.stat_label)).setText(tile.label());
            row.addView(view);
        }

        // Flags of the visited countries
        var visited = new ArrayList<MapData.Country>();
        for (var country : data.countries) {
            var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
            if (place != null && place.isVisited())
                visited.add(country);
        }
        visited.sort((a, b) -> collator.compare(a.name(context), b.name(context)));
        var flags = new ArrayList<String>();
        for (var country : visited)
            flags.add(country.flag());
        setCard(R.id.passport_flags_card, R.id.passport_flags_count, R.id.passport_flags_label, flags, " ");

        // Continents
        LinearLayout continentsList = findViewById(R.id.passport_continents_list);
        continentsList.removeAllViews();
        var continents = context.getResources().getStringArray(R.array.continents);
        var continentEmojis = context.getResources().getStringArray(R.array.continent_emojis);
        for (var i = 0; i < continents.length; i++) {
            var count = stats.continentCounts().get(i);
            addProgress(continentsList, continentEmojis[i] + "  " + continents[i], count.visited(), count.total())
                .setAlpha(count.visited() > 0 ? 1 : 0.7f);
        }

        // Regions per country, the most complete first
        LinearLayout regionsList = findViewById(R.id.passport_regions_list);
        regionsList.removeAllViews();
        var regionCountries = new ArrayList<MapData.Country>();
        for (var country : visited) {
            if (Stats.visitedRegions(data, places, country.code()) > 0)
                regionCountries.add(country);
        }
        regionCountries.sort((a, b) -> Float.compare(regionsDone(data, places, b), regionsDone(data, places, a)));
        for (var country : regionCountries) {
            addProgress(regionsList, country.flag() + "  " + country.name(context),
                Stats.visitedRegions(data, places, country.code()), data.getRegions(country.code()).size());
        }
        setVisible(regionsList.getChildCount() > 0, R.id.passport_regions_card);

        // Cities and airports
        var cities = new ArrayList<String>();
        for (var place : places.getPlaces(Place.TYPE_CITY)) {
            var city = data.getCity(place.code());
            var country = city != null ? data.getCountry(city.country()) : null;
            if (place.isVisited() && city != null && country != null)
                cities.add(country.flag() + " " + city.name());
        }
        cities.sort(collator);
        setCard(R.id.passport_cities_card, R.id.passport_cities_count, R.id.passport_cities_label, cities, "\n");
        var airports = new ArrayList<String>();
        for (var place : places.getPlaces(Place.TYPE_AIRPORT)) {
            var airport = data.getAirport(place.code());
            var country = airport != null ? data.getCountry(airport.country()) : null;
            if (place.isVisited() && airport != null && country != null)
                airports.add(country.flag() + " " + airport.code());
        }
        airports.sort(collator);
        setCard(
            R.id.passport_airports_card, R.id.passport_airports_count, R.id.passport_airports_label, airports, "\n");
        setVisible(!cities.isEmpty() || !airports.isEmpty(), R.id.passport_places_row);

        // Highlights
        LinearLayout highlightsList = findViewById(R.id.passport_highlights_list);
        highlightsList.removeAllViews();
        var longestTrip = stats.longestTrip();
        if (longestTrip != null) {
            var days = (int)longestTrip.days();
            addHighlight(highlightsList, context.getString(R.string.passport_longest_trip_label),
                longestTrip.name() + ", " + context.getResources().getQuantityString(R.plurals.days, days, days));
        }
        var topCountries = new ArrayList<String>();
        for (var code : stats.topCountries()) {
            var country = data.getCountry(code);
            if (country != null)
                topCountries.add(country.flag() + " " + country.name(context));
        }
        if (!topCountries.isEmpty()) {
            addHighlight(highlightsList, context.getString(R.string.passport_top_countries_label),
                String.join(", ", topCountries));
        }
        if (stats.wishlist() > 0) {
            addHighlight(
                highlightsList, context.getString(R.string.passport_wishlist_label), String.valueOf(stats.wishlist()));
        }
        setVisible(highlightsList.getChildCount() > 0, R.id.passport_highlights_card);
    }

    private static void addTile(List<Tile> tiles, int icon, long value, int label, int color) {
        if (value > 0)
            tiles.add(new Tile(icon, String.valueOf(value), label, color));
    }

    private static float regionsDone(MapData data, Places places, MapData.Country country) {
        return (float)Stats.visitedRegions(data, places, country.code()) / data.getRegions(country.code()).size();
    }

    /// Shows a card with the count and the items, hidden without items
    private void setCard(int cardId, int countId, int labelId, List<String> items, String separator) {
        ((TextView)findViewById(countId)).setText(String.valueOf(items.size()));
        ((TextView)findViewById(labelId)).setText(String.join(separator, items));
        setVisible(!items.isEmpty(), cardId);
    }

    private void setVisible(boolean visible, int... ids) {
        for (var id : ids)
            findViewById(id).setVisibility(visible ? View.VISIBLE : View.GONE);
    }

    private static View addProgress(ViewGroup parent, String name, int visited, int total) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.item_continent, parent, false);
        ((TextView)view.findViewById(R.id.continent_name)).setText(name);
        ((TextView)view.findViewById(R.id.continent_count))
            .setText(total > 0 ? visited + " / " + total : String.valueOf(visited));
        ProgressBar progress = view.findViewById(R.id.continent_progress);
        progress.setMax(Math.max(total, 1));
        progress.setProgress(visited);
        parent.addView(view);
        return view;
    }

    private static void addHighlight(ViewGroup parent, String label, String value) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.item_highlight, parent, false);
        ((TextView)view.findViewById(R.id.highlight_label)).setText(label);
        ((TextView)view.findViewById(R.id.highlight_value)).setText(value);
        parent.addView(view);
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

import java.text.NumberFormat;
import java.time.LocalDate;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.List;

import android.app.AlertDialog;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.NumberPicker;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.Stats;
import nl.plaatsoft.plaatplaces.components.CountryAdapter;
import nl.plaatsoft.plaatplaces.components.MapView;
import nl.plaatsoft.plaatplaces.models.Place;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;

import org.jspecify.annotations.Nullable;

/// A country with its status, first visit, note and the regions, cities and airports to check
public class CountryActivity extends BaseActivity {
    private static final int[] STATUS_ORDER = {
        Place.STATUS_VISITED, Place.STATUS_LIVED, Place.STATUS_WISHLIST, Place.STATUS_NONE};

    private final Runnable onPlacesChange = this::update;

    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) View header;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText noteInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) CountryAdapter adapter;
    private @Nullable MapData data;
    private MapData.@Nullable Country country;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_country);
        places = Places.get(this);
        RecyclerView list = findViewById(R.id.country_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), list);
        findViewById(R.id.country_back_button).setOnClickListener(view -> finish());
        mapView = findViewById(R.id.country_map);
        mapView.setMarkers(MapRenderer.MARKERS_CITIES);

        header = LayoutInflater.from(this).inflate(R.layout.view_country_header, list, false);
        noteInput = header.findViewById(R.id.country_note_input);
        adapter = new CountryAdapter(header, this::onRowClick);
        list.setAdapter(adapter);

        var code = getIntent().getStringExtra("country");
        loadMapData(data -> {
            var country = code != null ? data.getCountry(code) : null;
            if (country == null) {
                finish();
                return;
            }
            this.data = data;
            this.country = country;
            setup(data, country);
        });
    }

    @Override
    protected void onPause() {
        super.onPause();
        var country = this.country;
        if (country != null)
            places.setNote(Place.TYPE_COUNTRY, country.code(), noteInput.getText().toString().trim());
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        places.removeListener(onPlacesChange);
    }

    private void setup(MapData data, MapData.Country country) {
        ((TextView)findViewById(R.id.country_title)).setText(country.flag() + " " + country.name(this));

        // The country itself stays light so its visited regions stand out
        var renderer = mapView.getRenderer();
        var hasRegions = !data.getRegions(country.code()).isEmpty();
        mapView.setData(data, new MapRenderer.Style() {
            @Override
            public int countryColor(MapData.Country other) {
                if (other.code().equals(country.code()) && !hasRegions)
                    return renderer.statusColor(places.getStatus(Place.TYPE_COUNTRY, country.code()));
                return renderer.landColor;
            }

            @Override
            public int regionColor(MapData.Region region) {
                return places.getStatus(Place.TYPE_REGION, region.code()) != Place.STATUS_NONE ? renderer.regionColor
                                                                                               : 0;
            }
        }, places);
        mapView.setFocusCountry(country.code());
        mapView.focus(country.focus());
        mapView.setOnTapListener((x, y, screenX, screenY) -> {
            var marker = mapView.findMarker(screenX, screenY);
            if (marker != null && marker.country().equals(country.code())) {
                toggle(marker.type(), marker.code());
                return;
            }
            var region = data.findRegion(x, y, country.code());
            if (region != null)
                toggle(Place.TYPE_REGION, region.code());
        });

        // Statuses
        LinearLayout statusesList = header.findViewById(R.id.country_statuses);
        var statuses = getResources().getStringArray(R.array.statuses);
        for (var status : STATUS_ORDER) {
            var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, statusesList, false);
            chip.setText(statuses[status]);
            chip.setOnClickListener(view -> places.setStatus(Place.TYPE_COUNTRY, country.code(), status, null));
            statusesList.addView(chip);
        }

        header.findViewById(R.id.country_year_button).setOnClickListener(view -> showYearDialog(country));
        var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
        var note = place != null ? place.note() : null;
        noteInput.setText(note != null ? note : "");

        places.addListener(onPlacesChange);
        update();
    }

    private void onRowClick(CountryAdapter.Row row) {
        toggle(row.type(), row.code());
    }

    private void toggle(int type, String code) {
        var country = this.country;
        if (country == null)
            return;
        var visited = places.getStatus(type, code) != Place.STATUS_NONE;
        places.setStatus(type, code, visited ? Place.STATUS_NONE : Place.STATUS_VISITED, country.code());
    }

    private void showYearDialog(MapData.Country country) {
        var currentYear = LocalDate.now(ZoneId.systemDefault()).getYear();
        var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
        var year = place != null ? place.year() : null;
        var picker = new NumberPicker(this);
        picker.setMinValue(1900);
        picker.setMaxValue(currentYear);
        picker.setValue(year != null ? year : currentYear);
        picker.setWrapSelectorWheel(false);
        new AlertDialog.Builder(this)
            .setTitle(R.string.country_year_button)
            .setView(picker)
            .setPositiveButton(R.string.country_year_save_button,
                (dialog, which) -> {
                    // A typed year is only used when the input loses its focus
                    picker.clearFocus();
                    places.setYear(country.code(), picker.getValue());
                })
            .setNeutralButton(
                R.string.country_year_clear_button, (dialog, which) -> places.setYear(country.code(), null))
            .setNegativeButton(R.string.country_year_cancel_button, null)
            .show();
    }

    private void update() {
        var data = this.data;
        var country = this.country;
        if (data == null || country == null)
            return;
        mapView.invalidate();

        // Header
        var status = places.getStatus(Place.TYPE_COUNTRY, country.code());
        LinearLayout statusesList = header.findViewById(R.id.country_statuses);
        for (var i = 0; i < STATUS_ORDER.length; i++)
            statusesList.getChildAt(i).setSelected(STATUS_ORDER[i] == status);
        var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
        var year = place != null ? place.year() : null;
        ((TextView)header.findViewById(R.id.country_year_label))
            .setText(year != null ? String.valueOf(year) : getString(R.string.country_year_unknown));
        var continents = getResources().getStringArray(R.array.continents);
        ((TextView)header.findViewById(R.id.country_info_label))
            .setText(getString(R.string.country_info_label, continents[Stats.continentIndex(country.continent())],
                NumberFormat.getIntegerInstance().format(country.area())));

        // Regions, cities and airports
        var regionRows = new ArrayList<CountryAdapter.Row>();
        for (var region : data.getRegions(country.code()))
            regionRows.add(row(Place.TYPE_REGION, region.code(), region.name(this), ""));
        var cityRows = new ArrayList<CountryAdapter.Row>();
        for (var city : data.getCities(country.code())) {
            cityRows.add(row(Place.TYPE_CITY, city.code(), city.name(),
                getString(
                    R.string.country_population_label, NumberFormat.getIntegerInstance().format(city.population()))));
        }
        var airportRows = new ArrayList<CountryAdapter.Row>();
        for (var airport : data.getAirports(country.code()))
            airportRows.add(row(Place.TYPE_AIRPORT, airport.code(), airport.name(), airport.code()));
        var rows = new ArrayList<CountryAdapter.Row>();
        addSection(rows, R.string.country_regions_label, regionRows);
        addSection(rows, R.string.country_cities_label, cityRows);
        addSection(rows, R.string.country_airports_label, airportRows);
        adapter.setRows(rows);
    }

    private CountryAdapter.Row row(int type, String code, String label, String details) {
        return new CountryAdapter.Row(
            false, label, details, type, code, places.getStatus(type, code) != Place.STATUS_NONE);
    }

    /// Adds a section with its items and how many of them are visited
    private void addSection(List<CountryAdapter.Row> rows, int label, List<CountryAdapter.Row> items) {
        if (items.isEmpty())
            return;
        var visited = 0;
        for (var item : items) {
            if (item.checked())
                visited++;
        }
        rows.add(CountryAdapter.Row.section(getString(label, visited, items.size())));
        rows.addAll(items);
    }
}

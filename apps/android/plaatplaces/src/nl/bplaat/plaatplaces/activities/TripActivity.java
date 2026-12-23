/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatplaces.activities;

import java.text.Collator;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.FormatStyle;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.app.DatePickerDialog;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import nl.bplaat.plaatplaces.MapData;
import nl.bplaat.plaatplaces.Places;
import nl.bplaat.plaatplaces.R;
import nl.bplaat.plaatplaces.components.TripsAdapter;
import nl.bplaat.plaatplaces.models.Trip;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

/// Adds or edits a trip with its dates, transport and countries
public class TripActivity extends BaseActivity {
    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText nameInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText noteInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout countriesList;
    private @Nullable MapData data;
    private long tripId = 0;
    private @Nullable LocalDate startDate;
    private @Nullable LocalDate endDate;
    private int transport = Trip.TRANSPORT_PLANE;
    private final ArrayList<String> countries = new ArrayList<>();

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_trip);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.trip_scroll));
        places = Places.get(this);
        nameInput = findViewById(R.id.trip_name_input);
        noteInput = findViewById(R.id.trip_note_input);
        countriesList = findViewById(R.id.trip_countries_list);

        findViewById(R.id.trip_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.trip_save_button).setOnClickListener(view -> save());
        findViewById(R.id.trip_start_button).setOnClickListener(view -> pickDate(startDate, date -> {
            startDate = date;
            var end = endDate;
            if (end == null || end.isBefore(date))
                endDate = date;
            updateForm();
        }));
        findViewById(R.id.trip_end_button)
            .setOnClickListener(view -> pickDate(endDate != null ? endDate : startDate, date -> {
                endDate = date;
                var start = startDate;
                if (start == null || start.isAfter(date))
                    startDate = date;
                updateForm();
            }));
        findViewById(R.id.trip_transport_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.trip_transport_button)
                .setSingleChoiceItems(getResources().getStringArray(R.array.transports), transport,
                    (dialog, which) -> {
                        dialog.dismiss();
                        transport = which;
                        updateForm();
                    })
                .show();
        });
        findViewById(R.id.trip_add_country_button).setOnClickListener(view -> showCountriesDialog());

        // Edit an existing trip
        var trip = places.getTrip(getIntent().getLongExtra("trip", 0));
        ((TextView)findViewById(R.id.trip_title))
            .setText(trip != null ? R.string.trip_edit_title : R.string.trip_add_title);
        if (trip != null) {
            tripId = trip.id();
            nameInput.setText(trip.name());
            startDate = trip.startDate();
            endDate = trip.endDate();
            transport = trip.transport();
            var note = trip.note();
            noteInput.setText(note != null ? note : "");
            countries.addAll(trip.countries());
            var deleteButton = findViewById(R.id.trip_delete_button);
            deleteButton.setVisibility(View.VISIBLE);
            deleteButton.setOnClickListener(view -> {
                new AlertDialog.Builder(this)
                    .setTitle(R.string.trip_delete_alert_title)
                    .setPositiveButton(R.string.trip_delete_button,
                        (dialog, which) -> {
                            places.deleteTrip(tripId);
                            finish();
                        })
                    .setNegativeButton(R.string.trip_cancel_button, null)
                    .show();
            });
        }
        if (savedInstanceState != null) {
            var start = savedInstanceState.getString("start_date");
            var end = savedInstanceState.getString("end_date");
            startDate = start != null ? LocalDate.parse(start) : null;
            endDate = end != null ? LocalDate.parse(end) : null;
            transport = savedInstanceState.getInt("transport");
            countries.clear();
            var savedCountries = savedInstanceState.getStringArrayList("countries");
            if (savedCountries != null)
                countries.addAll(savedCountries);
        }
        updateForm();

        loadMapData(data -> {
            this.data = data;
            updateForm();
        });
    }

    @Override
    public void onSaveInstanceState(Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        savedInstanceState.putString("start_date", startDate != null ? startDate.toString() : null);
        savedInstanceState.putString("end_date", endDate != null ? endDate.toString() : null);
        savedInstanceState.putInt("transport", transport);
        savedInstanceState.putStringArrayList("countries", countries);
    }

    private void pickDate(@Nullable LocalDate date, Consumer<LocalDate> callback) {
        var initial = date != null ? date : LocalDate.now(ZoneId.systemDefault());
        new DatePickerDialog(this,
            (view, year, month, day)
                -> callback.accept(LocalDate.of(year, month + 1, day)),
            initial.getYear(), initial.getMonthValue() - 1, initial.getDayOfMonth())
            .show();
    }

    private void showCountriesDialog() {
        var data = this.data;
        if (data == null)
            return;
        var sorted = new ArrayList<>(data.countries);
        var collator = Collator.getInstance();
        sorted.sort((a, b) -> collator.compare(a.name(this), b.name(this)));
        var names = new String[sorted.size()];
        var checked = new boolean[sorted.size()];
        for (var i = 0; i < sorted.size(); i++) {
            names[i] = sorted.get(i).flag() + " " + sorted.get(i).name(this);
            checked[i] = countries.contains(sorted.get(i).code());
        }
        new AlertDialog.Builder(this)
            .setTitle(R.string.trip_add_country_button)
            .setMultiChoiceItems(names, checked, (dialog, which, isChecked) -> checked[which] = isChecked)
            .setPositiveButton(R.string.trip_countries_done_button,
                (dialog, which) -> {
                    // Keep the order the countries were added in
                    for (var i = 0; i < sorted.size(); i++) {
                        var code = sorted.get(i).code();
                        if (checked[i] && !countries.contains(code))
                            countries.add(code);
                        if (!checked[i])
                            countries.remove(code);
                    }
                    updateForm();
                })
            .setNegativeButton(R.string.trip_cancel_button, null)
            .show();
    }

    private void updateForm() {
        var formatter = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM);
        var start = startDate;
        var end = endDate;
        ((TextView)findViewById(R.id.trip_start_label))
            .setText(start != null ? formatter.format(start) : getString(R.string.trip_no_date));
        ((TextView)findViewById(R.id.trip_end_label))
            .setText(end != null ? formatter.format(end) : getString(R.string.trip_no_date));
        ((TextView)findViewById(R.id.trip_transport_label))
            .setText(getResources().getStringArray(R.array.transports)[transport]);
        ((ImageView)findViewById(R.id.trip_transport_icon)).setImageResource(TripsAdapter.transportIcon(transport));

        var data = this.data;
        countriesList.removeAllViews();
        if (data == null)
            return;
        for (var code : new ArrayList<>(countries)) {
            var country = data.getCountry(code);
            if (country == null)
                continue;
            var view = LayoutInflater.from(this).inflate(R.layout.item_trip_country, countriesList, false);
            ((TextView)view.findViewById(R.id.trip_country_flag)).setText(country.flag());
            ((TextView)view.findViewById(R.id.trip_country_name)).setText(country.name(this));
            view.findViewById(R.id.trip_country_remove_button).setOnClickListener(button -> {
                countries.remove(code);
                updateForm();
            });
            countriesList.addView(view);
        }
    }

    private void save() {
        var name = nameInput.getText().toString().trim();
        if (name.isEmpty()) {
            Snackbar.make(nameInput, R.string.trip_name_required_message, Snackbar.LENGTH_SHORT).show();
            return;
        }
        var note = noteInput.getText().toString().trim();
        places.saveTrip(new Trip(
            tripId, name, startDate, endDate, transport, note.isEmpty() ? null : note, List.copyOf(countries)));
        finish();
    }
}

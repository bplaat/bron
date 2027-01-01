/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.time.LocalDate;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.FormatStyle;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.stream.Collectors;

import android.app.AlertDialog;
import android.app.DatePickerDialog;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.components.CountriesDialogBuilder;
import nl.plaatsoft.plaatplaces.components.TripsAdapter;
import nl.plaatsoft.plaatplaces.models.Trip;

import org.jspecify.annotations.Nullable;

/// Adds or edits a trip with its dates, transport and countries
public class TripActivity extends BaseActivity {
    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText nameInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText noteInput;
    private final Signal<@Nullable MapData> data = signal(null);
    private final Signal<@Nullable LocalDate> startDate = signal(null);
    private final Signal<@Nullable LocalDate> endDate = signal(null);
    private final Signal<Integer> transport = signal(Trip.TRANSPORT_PLANE);
    private final Signal<List<String>> countries = signal(List.of());
    private long tripId = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_trip);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.trip_scroll));
        places = Places.get(this);
        nameInput = findViewById(R.id.trip_name_input);
        noteInput = findViewById(R.id.trip_note_input);

        findViewById(R.id.trip_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.trip_save_button).setOnClickListener(view -> save());
        findViewById(R.id.trip_start_button).setOnClickListener(view -> pickDate(startDate.get(), date -> batch(() -> {
            startDate.set(date);
            var end = endDate.get();
            if (end == null || end.isBefore(date))
                endDate.set(date);
        })));
        findViewById(R.id.trip_end_button).setOnClickListener(view -> {
            var end = endDate.get();
            pickDate(end != null ? end : startDate.get(), date -> batch(() -> {
                endDate.set(date);
                var start = startDate.get();
                if (start == null || start.isAfter(date))
                    startDate.set(date);
            }));
        });
        findViewById(R.id.trip_transport_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.trip_transport_button)
                .setSingleChoiceItems(getResources().getStringArray(R.array.transports), transport.get(),
                    (dialog, which) -> {
                        dialog.dismiss();
                        transport.set(which);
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
            startDate.set(trip.startDate());
            endDate.set(trip.endDate());
            transport.set(trip.transport());
            var note = trip.note();
            noteInput.setText(note != null ? note : "");
            countries.set(trip.countries());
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
            startDate.set(start != null ? LocalDate.parse(start) : null);
            endDate.set(end != null ? LocalDate.parse(end) : null);
            transport.set(savedInstanceState.getInt("transport"));
            var savedCountries = savedInstanceState.getStringArrayList("countries");
            countries.set(savedCountries != null ? List.copyOf(savedCountries) : List.of());
        }

        // Form
        var formatter = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM);
        text(findViewById(R.id.trip_start_label), () -> formatDate(formatter, startDate.get()));
        text(findViewById(R.id.trip_end_label), () -> formatDate(formatter, endDate.get()));
        var transports = getResources().getStringArray(R.array.transports);
        text(findViewById(R.id.trip_transport_label), () -> transports[transport.get()]);
        bind(findViewById(R.id.trip_transport_icon), ImageView::setImageResource,
            () -> TripsAdapter.transportIcon(transport.get()));
        LinearLayout countriesList = findViewById(R.id.trip_countries_list);
        effect(() -> {
            countriesList.removeAllViews();
            var data = this.data.get();
            if (data == null)
                return;
            for (var code : countries.get()) {
                var country = data.getCountry(code);
                if (country == null)
                    continue;
                var view = LayoutInflater.from(this).inflate(R.layout.item_trip_country, countriesList, false);
                ((TextView)view.findViewById(R.id.trip_country_flag)).setText(country.flag());
                ((TextView)view.findViewById(R.id.trip_country_name)).setText(country.name(this));
                view.findViewById(R.id.trip_country_remove_button)
                    .setOnClickListener(button
                        -> countries.set(countries.get()
                                .stream()
                                .filter(other -> !other.equals(code))
                                .collect(Collectors.toList())));
                countriesList.addView(view);
            }
        });

        loadMapData(data::set);
    }

    @Override
    public void onSaveInstanceState(Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        var start = startDate.get();
        var end = endDate.get();
        savedInstanceState.putString("start_date", start != null ? start.toString() : null);
        savedInstanceState.putString("end_date", end != null ? end.toString() : null);
        savedInstanceState.putInt("transport", transport.get());
        savedInstanceState.putStringArrayList("countries", new ArrayList<>(countries.get()));
    }

    private void pickDate(@Nullable LocalDate date, Consumer<LocalDate> callback) {
        var initial = date != null ? date : LocalDate.now(ZoneId.systemDefault());
        new DatePickerDialog(this,
            (view, year, month, day)
                -> callback.accept(LocalDate.of(year, month + 1, day)),
            initial.getYear(), initial.getMonthValue() - 1, initial.getDayOfMonth())
            .show();
    }

    private String formatDate(DateTimeFormatter formatter, @Nullable LocalDate date) {
        return date != null ? formatter.format(date) : getString(R.string.trip_no_date);
    }

    private void showCountriesDialog() {
        var data = this.data.get();
        if (data == null)
            return;
        new CountriesDialogBuilder(this, data, countries.get(), checked -> countries.set(List.copyOf(checked))).show();
    }

    private void save() {
        var name = nameInput.getText().toString().trim();
        if (name.isEmpty()) {
            Snackbar.make(nameInput, R.string.trip_name_required_message, Snackbar.LENGTH_SHORT).show();
            return;
        }
        var note = noteInput.getText().toString().trim();
        places.saveTrip(new Trip(tripId, name, startDate.get(), endDate.get(), transport.get(),
            note.isEmpty() ? null : note, countries.get()));
        finish();
    }
}

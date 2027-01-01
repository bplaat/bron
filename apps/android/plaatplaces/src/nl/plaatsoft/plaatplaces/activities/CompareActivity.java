/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.IOException;
import java.util.Map;
import java.util.function.IntConsumer;

import android.content.res.ColorStateList;
import android.net.Uri;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.components.MapView;
import nl.plaatsoft.plaatplaces.models.Place;

import org.json.JSONException;
import org.jspecify.annotations.Nullable;

/// Compares the visited countries of the selected profile with another profile or the backup of a friend
public class CompareActivity extends BaseActivity {
    private final ActivityResultLauncher<String[]> backupLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocument(), this::openBackup);

    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private final Signal<@Nullable Other> other = signal(null);

    /// The countries of the profile or friend to compare with, and the index of its chip
    private record Other(int chip, String name, Map<String, Place> countries) {}

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_compare);
        EdgeToEdgeUtils.applyWindowInsets(getWindow());
        places = Places.get(this);
        mapView = findViewById(R.id.compare_map);
        LinearLayout othersList = findViewById(R.id.compare_others);
        findViewById(R.id.compare_back_button).setOnClickListener(view -> finish());

        // Other profiles and a friend's backup to compare with
        for (var profile : places.getProfiles()) {
            if (profile.id() == places.getProfileId())
                continue;
            addChip(othersList, profile.name(),
                chip
                -> other.set(new Other(chip, profile.name(), places.loadPlaces(profile.id()).get(Place.TYPE_COUNTRY))));
        }
        addChip(
            othersList, getString(R.string.compare_backup_button), chip -> backupLauncher.launch(new String[] {"*/*"}));

        loadMapData(data -> {
            var renderer = mapView.getRenderer();
            mapView.setData(data, country -> {
                var me = isVisited(places.getPlace(Place.TYPE_COUNTRY, country.code()));
                var theirs = other.get();
                var them = theirs != null && isVisited(theirs.countries().get(country.code()));
                if (me && them)
                    return renderer.bothColor;
                if (me)
                    return renderer.visitedColor;
                return them ? renderer.otherColor : renderer.landColor;
            }, null);
            mapView.setShowRegions(false);
            LinearLayout legend = findViewById(R.id.compare_legend);
            effect(() -> {
                mapView.invalidate();
                updateLegend(legend, data, other.get());
            });
        });

        if (othersList.getChildCount() > 1)
            othersList.getChildAt(0).performClick();
    }

    /// Adds a chip that is selected while its profile is compared, the click listener gets its index
    private void addChip(LinearLayout parent, String label, IntConsumer onClick) {
        var index = parent.getChildCount();
        var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, parent, false);
        chip.setText(label);
        chip.setOnClickListener(view -> onClick.accept(index));
        bind(chip, View::setSelected, () -> {
            var current = other.get();
            return current != null && current.chip() == index;
        });
        parent.addView(chip);
    }

    private static boolean isVisited(@Nullable Place place) {
        return place != null && place.isVisited();
    }

    private void openBackup(@Nullable Uri uri) {
        if (uri == null)
            return;
        try {
            var profiles = Places.readBackup(this, uri);
            if (profiles.isEmpty())
                throw new JSONException("The backup has no profiles");
            var profile = profiles.get(0);
            LinearLayout othersList = findViewById(R.id.compare_others);
            other.set(new Other(
                othersList.getChildCount() - 1, profile.name(), profile.placesByType().get(Place.TYPE_COUNTRY)));
        } catch (IOException | JSONException exception) {
            Snackbar.make(mapView, R.string.compare_backup_error_message, Snackbar.LENGTH_SHORT).show();
        }
    }

    private void updateLegend(LinearLayout legend, MapData data, @Nullable Other theirs) {
        var onlyMe = 0;
        var both = 0;
        var onlyThem = 0;
        for (var country : data.countries) {
            var me = isVisited(places.getPlace(Place.TYPE_COUNTRY, country.code()));
            var them = theirs != null && isVisited(theirs.countries().get(country.code()));
            if (me && them)
                both++;
            else if (me)
                onlyMe++;
            else if (them)
                onlyThem++;
        }

        var renderer = mapView.getRenderer();
        legend.removeAllViews();
        addLegend(
            legend, renderer.visitedColor, getString(R.string.compare_only_label, places.getProfile().name()), onlyMe);
        if (theirs == null)
            return;
        addLegend(legend, renderer.bothColor, getString(R.string.compare_both_label), both);
        addLegend(legend, renderer.otherColor, getString(R.string.compare_only_label, theirs.name()), onlyThem);
    }

    private void addLegend(LinearLayout legend, int color, String label, int count) {
        var view = LayoutInflater.from(this).inflate(R.layout.item_legend, legend, false);
        view.findViewById(R.id.legend_color).setBackgroundTintList(ColorStateList.valueOf(color));
        ((TextView)view.findViewById(R.id.legend_label)).setText(label);
        ((TextView)view.findViewById(R.id.legend_count)).setText(String.valueOf(count));
        legend.addView(view);
    }
}

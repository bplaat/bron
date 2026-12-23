/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatplaces.activities;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Map;

import android.content.res.ColorStateList;
import android.net.Uri;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.plaatplaces.MapData;
import nl.bplaat.plaatplaces.MapRenderer;
import nl.bplaat.plaatplaces.Places;
import nl.bplaat.plaatplaces.R;
import nl.bplaat.plaatplaces.components.MapView;
import nl.bplaat.plaatplaces.models.Place;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONException;
import org.jspecify.annotations.Nullable;

/// Compares the visited countries of the selected profile with another profile or the backup of a friend
public class CompareActivity extends BaseActivity {
    private final ActivityResultLauncher<String[]> backupLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocument(), this::openBackup);

    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout othersList;
    private @Nullable MapData data;
    private @Nullable Map<String, Place> theirs;
    private String theirName = "";

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_compare);
        EdgeToEdgeUtils.applyWindowInsets(getWindow());
        places = Places.get(this);
        mapView = findViewById(R.id.compare_map);
        othersList = findViewById(R.id.compare_others);
        findViewById(R.id.compare_back_button).setOnClickListener(view -> finish());

        // Other profiles and a friend's backup to compare with
        for (var profile : places.getProfiles()) {
            if (profile.id() == places.getProfileId())
                continue;
            addChip(profile.name(), view -> {
                selectChip(view);
                compareWith(profile.name(), places.loadPlaces(profile.id()).get(Place.TYPE_COUNTRY));
            });
        }
        addChip(getString(R.string.compare_backup_button), view -> backupLauncher.launch(new String[] {"*/*"}));

        loadMapData(data -> {
            this.data = data;
            var renderer = mapView.getRenderer();
            mapView.setData(data, country -> {
                var me = isVisited(places.getPlace(Place.TYPE_COUNTRY, country.code()));
                var them = theirs != null && isVisited(theirs.get(country.code()));
                if (me && them)
                    return renderer.bothColor;
                if (me)
                    return renderer.visitedColor;
                return them ? renderer.otherColor : renderer.landColor;
            }, null);
            mapView.setShowRegions(false);
            update();
        });

        if (othersList.getChildCount() > 1)
            othersList.getChildAt(0).performClick();
    }

    private void addChip(String label, View.OnClickListener listener) {
        var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, othersList, false);
        chip.setText(label);
        chip.setOnClickListener(listener);
        othersList.addView(chip);
    }

    private void selectChip(View selected) {
        var index = othersList.indexOfChild(selected);
        for (var i = 0; i < othersList.getChildCount(); i++)
            othersList.getChildAt(i).setSelected(i == index);
    }

    private static boolean isVisited(@Nullable Place place) {
        return place != null && place.isVisited();
    }

    private void openBackup(@Nullable Uri uri) {
        if (uri == null)
            return;
        try (var inputStream = getContentResolver().openInputStream(uri)) {
            if (inputStream == null)
                throw new IOException("Can't open the backup");
            var profiles = Places.readBackup(new String(inputStream.readAllBytes(), StandardCharsets.UTF_8));
            if (profiles.isEmpty())
                throw new JSONException("The backup has no profiles");
            selectChip(othersList.getChildAt(othersList.getChildCount() - 1));
            var profile = profiles.get(0);
            compareWith(profile.name(), profile.placesByType().get(Place.TYPE_COUNTRY));
        } catch (IOException | JSONException exception) {
            Snackbar.make(mapView, R.string.compare_backup_error_message, Snackbar.LENGTH_SHORT).show();
        }
    }

    private void compareWith(String name, Map<String, Place> theirs) {
        theirName = name;
        this.theirs = theirs;
        update();
    }

    private void update() {
        var data = this.data;
        if (data == null)
            return;
        mapView.invalidate();

        var onlyMe = 0;
        var both = 0;
        var onlyThem = 0;
        for (var country : data.countries) {
            var me = isVisited(places.getPlace(Place.TYPE_COUNTRY, country.code()));
            var them = theirs != null && isVisited(theirs.get(country.code()));
            if (me && them)
                both++;
            else if (me)
                onlyMe++;
            else if (them)
                onlyThem++;
        }

        var renderer = mapView.getRenderer();
        LinearLayout legend = findViewById(R.id.compare_legend);
        legend.removeAllViews();
        addLegend(
            legend, renderer.visitedColor, getString(R.string.compare_only_label, places.getProfile().name()), onlyMe);
        if (theirs == null)
            return;
        addLegend(legend, renderer.bothColor, getString(R.string.compare_both_label), both);
        addLegend(legend, renderer.otherColor, getString(R.string.compare_only_label, theirName), onlyThem);
    }

    private void addLegend(LinearLayout legend, int color, String label, int count) {
        var view = LayoutInflater.from(this).inflate(R.layout.item_legend, legend, false);
        view.findViewById(R.id.legend_color).setBackgroundTintList(ColorStateList.valueOf(color));
        ((TextView)view.findViewById(R.id.legend_label)).setText(label);
        ((TextView)view.findViewById(R.id.legend_count)).setText(String.valueOf(count));
        legend.addView(view);
    }
}

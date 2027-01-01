/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.onCleanup;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.IOException;
import java.time.LocalDate;
import java.time.ZoneId;

import android.app.AlertDialog;
import android.content.Intent;
import android.graphics.RectF;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.ViewFlipper;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.BottomNavigationView;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Computed;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.MapRenderer;
import nl.plaatsoft.plaatplaces.Places;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.ShareImage;
import nl.plaatsoft.plaatplaces.Stats;
import nl.plaatsoft.plaatplaces.components.CountriesAdapter;
import nl.plaatsoft.plaatplaces.components.GlobeView;
import nl.plaatsoft.plaatplaces.components.MapView;
import nl.plaatsoft.plaatplaces.components.PassportView;
import nl.plaatsoft.plaatplaces.components.TripsAdapter;
import nl.plaatsoft.plaatplaces.models.Place;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int TAB_MAP = 0;
    private static final int TAB_PLACES = 3;
    private static final int[] TAB_ITEMS = {
        R.id.main_map_button, R.id.main_passport_button, R.id.main_trips_button, R.id.main_places_button};

    private static final int MODE_COUNTRIES = 0;
    private static final int MODE_REGIONS = 1;
    private static final int MODE_CITIES = 2;
    private static final int MODE_AIRPORTS = 3;
    private static final int MODE_TIMELINE = 4;
    private static final int TIMELINE_STEP = 700;
    private static final RectF EUROPE = new RectF(-1000, MapData.millerY(-6000), 2800, MapData.millerY(-3600));

    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final Handler handler = new Handler(Looper.getMainLooper());
    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private final Signal<Integer> tab = signal(TAB_MAP);
    private final Signal<Boolean> searchOpen = signal(false);
    private final Signal<String> query = signal("");
    private final Signal<Boolean> globeShown = signal(false);
    private final Signal<Integer> mode = signal(MODE_COUNTRIES);
    private final Signal<Integer> filter = signal(CountriesAdapter.FILTER_ALL);
    private final Signal<Boolean> timelinePlaying = signal(false);
    private final Signal<Integer> timelineProgress = signal(0);

    /// The year of the first visit, where the timeline starts
    private final Computed<Integer> timelineStart = computed(() -> {
        places.version();
        var start = LocalDate.now(ZoneId.systemDefault()).getYear();
        for (var place : places.getPlaces(Place.TYPE_COUNTRY)) {
            var year = place.year();
            if (year != null && place.isVisited())
                start = Math.min(start, year);
        }
        return start;
    });
    private final Computed<Integer> timelineYear = computed(() -> timelineStart.get() + timelineProgress.get());
    private final Runnable timelineStep = new Runnable() {
        @Override
        public void run() {
            if (timelineProgress.get() >= timelineSeek.getMax()) {
                timelinePlaying.set(false);
                return;
            }
            timelineProgress.set(timelineProgress.get() + 1);
            handler.postDelayed(this, TIMELINE_STEP);
        }
    };

    private @SuppressWarnings({"null", "NullAway.Init"}) ViewFlipper viewFlipper;
    private @SuppressWarnings({"null", "NullAway.Init"}) ScrollView noDataPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) BottomNavigationView bottomNavigation;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) GlobeView globeView;
    private @SuppressWarnings({"null", "NullAway.Init"}) SeekBar timelineSeek;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton globeButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton shareButton;
    private @Nullable MapData data;
    private int oldLanguage = -1;
    private int oldTheme = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        places = Places.get(this);
        bottomNavigation = findViewById(R.id.main_bottom_navigation);
        noDataPage = findViewById(R.id.main_no_data_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), bottomNavigation, noDataPage);
        viewFlipper = findViewById(R.id.main_view_flipper);
        mapView = findViewById(R.id.main_map);
        globeView = findViewById(R.id.main_globe);
        timelineSeek = findViewById(R.id.main_timeline_seek);
        TextView title = findViewById(R.id.main_title);
        EditText searchInput = findViewById(R.id.main_search_input);
        ImageButton searchButton = findViewById(R.id.main_search_button);
        globeButton = findViewById(R.id.main_globe_button);
        shareButton = findViewById(R.id.main_share_button);
        ImageButton timelinePlayButton = findViewById(R.id.main_timeline_play_button);

        // App bar
        searchButton.setOnClickListener(view -> searchOpen.set(!searchOpen.get()));
        globeButton.setOnClickListener(view -> globeShown.set(!globeShown.get()));
        shareButton.setOnClickListener(view -> {
            var data = this.data;
            if (data == null)
                return;
            try {
                ShareImage.share(this, data, places);
            } catch (IOException exception) {
                Snackbar.make(view, R.string.main_share_error_message, Snackbar.LENGTH_SHORT)
                    .setAnchorView(bottomNavigation)
                    .show();
            }
        });
        findViewById(R.id.main_options_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Back closes the search first and then goes back to the map
        var backCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                if (searchOpen.get())
                    searchOpen.set(false);
                else
                    openTab(TAB_MAP);
            }
        };
        getOnBackPressedDispatcher().addCallback(this, backCallback);

        // Tabs
        bottomNavigation.setOnItemSelectedListener(item -> {
            for (var i = 0; i < TAB_ITEMS.length; i++) {
                if (TAB_ITEMS[i] == item.getItemId())
                    openTab(i);
            }
        });
        findViewById(R.id.passport_map).setOnClickListener(view -> openTab(TAB_MAP));
        findViewById(R.id.main_add_trip_button)
            .setOnClickListener(view -> startActivity(new Intent(this, TripActivity.class)));

        // Timeline
        timelinePlayButton.setOnClickListener(view -> batch(() -> {
            if (!timelinePlaying.get() && timelineProgress.get() >= timelineSeek.getMax())
                timelineProgress.set(0);
            timelinePlaying.set(!timelinePlaying.get());
        }));
        timelineSeek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                timelineProgress.set(progress);
            }

            @Override
            public void onStartTrackingTouch(SeekBar seekBar) {
                timelinePlaying.set(false);
            }

            @Override
            public void onStopTrackingTouch(SeekBar seekBar) {}
        });

        if (savedInstanceState != null) {
            tab.set(savedInstanceState.getInt("tab", TAB_MAP));
            mode.set(savedInstanceState.getInt("mode", MODE_COUNTRIES));
            filter.set(savedInstanceState.getInt("filter", CountriesAdapter.FILTER_ALL));
            globeShown.set(savedInstanceState.getBoolean("globe"));
        }

        scope.run(() -> {
            // App bar and tabs
            var tabTitles = getResources().getStringArray(R.array.tab_titles);
            text(title, () -> tabTitles[tab.get()]);
            visible(title, () -> !searchOpen.get());
            visible(searchInput, searchOpen);
            input(searchInput, query);
            visible(searchButton, () -> tab.get() == TAB_PLACES);
            bind(searchButton, ImageButton::setImageResource,
                () -> searchOpen.get() ? R.drawable.ic_close : R.drawable.ic_magnify);
            effect(() -> {
                var inputMethodManager = getSystemService(InputMethodManager.class);
                if (searchOpen.get()) {
                    searchInput.requestFocus();
                    inputMethodManager.showSoftInput(searchInput, 0);
                } else {
                    query.set("");
                    inputMethodManager.hideSoftInputFromWindow(searchInput.getWindowToken(), 0);
                }
            });
            visible(globeButton, () -> tab.get() == TAB_MAP);
            bind(globeButton, ImageButton::setImageResource,
                () -> globeShown.get() ? R.drawable.ic_map : R.drawable.ic_earth);
            visible(globeView, globeShown);
            visible(mapView, () -> !globeShown.get());
            bind(viewFlipper, ViewFlipper::setDisplayedChild, tab);
            bind(bottomNavigation, BottomNavigationView::setSelectedItemId, () -> TAB_ITEMS[tab.get()]);
            visible(findViewById(R.id.main_filters_scroll), () -> tab.get() == TAB_PLACES);
            effect(() -> backCallback.setEnabled(searchOpen.get() || tab.get() != TAB_MAP));

            // Map modes and place filters
            LinearLayout modesList = findViewById(R.id.main_modes);
            var modes = getResources().getStringArray(R.array.map_modes);
            for (var i = 0; i < modes.length; i++)
                addChip(modesList, R.layout.item_chip_elevated, modes[i], mode, i);
            LinearLayout filtersList = findViewById(R.id.main_filters);
            addChip(filtersList, R.layout.item_chip, getString(R.string.places_filter_all), filter,
                CountriesAdapter.FILTER_ALL);
            var statuses = getResources().getStringArray(R.array.statuses);
            for (var status :
                new int[] {Place.STATUS_VISITED, Place.STATUS_LIVED, Place.STATUS_WISHLIST, Place.STATUS_NONE})
                addChip(filtersList, R.layout.item_chip, statuses[status], filter, status);

            // Timeline
            visible(findViewById(R.id.main_timeline), () -> mode.get() == MODE_TIMELINE);
            bind(timelinePlayButton, ImageButton::setImageResource,
                () -> timelinePlaying.get() ? R.drawable.ic_pause : R.drawable.ic_play);
            bind(timelineSeek, SeekBar::setMax,
                () -> LocalDate.now(ZoneId.systemDefault()).getYear() - timelineStart.get());
            bind(timelineSeek, SeekBar::setProgress, timelineProgress);
            effect(() -> {
                // Changing the map mode stops the timeline
                mode.get();
                timelinePlaying.set(false);
            });
            effect(() -> {
                if (timelinePlaying.get()) {
                    handler.postDelayed(timelineStep, TIMELINE_STEP);
                    onCleanup(() -> handler.removeCallbacks(timelineStep));
                }
            });
            text(findViewById(R.id.main_timeline_label), () -> {
                places.version();
                var year = timelineYear.get();
                var count = 0;
                for (var place : places.getPlaces(Place.TYPE_COUNTRY)) {
                    var placeYear = place.year();
                    if (placeYear != null && place.isVisited() && placeYear <= year)
                        count++;
                }
                return getResources().getQuantityString(R.plurals.main_timeline_label, count, year, count);
            });
        });

        loadMapData(this::onDataLoaded);

        UpdateAlert.checkAndShow(this, bottomNavigation,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/plaatplaces/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/plaatplaces/v%s");
    }

    @Override
    protected void onPause() {
        super.onPause();
        if (data != null && mapView.getWidth() > 0)
            settings.setMapCamera(mapView.getCamera());
    }

    @Override
    public void onSaveInstanceState(Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        savedInstanceState.putInt("tab", tab.get());
        savedInstanceState.putInt("mode", mode.get());
        savedInstanceState.putInt("filter", filter.get());
        savedInstanceState.putBoolean("globe", globeShown.get());
    }

    private void onDataLoaded(MapData data) {
        if (data.countries.isEmpty()) {
            openTab(TAB_MAP);
            for (var view : new View[] {viewFlipper, bottomNavigation, globeButton, shareButton})
                view.setVisibility(View.GONE);
            noDataPage.setVisibility(View.VISIBLE);
            return;
        }

        this.data = data;
        var renderer = mapView.getRenderer();
        mapView.setData(data, renderer.statusStyle(places), places);
        mapView.setOnTapListener(this::onMapTap);
        var camera = settings.getMapCamera();
        if (camera != null)
            mapView.setCamera(camera);
        else
            mapView.focus(EUROPE);
        globeView.setData(data, renderer.statusStyle(places), places);
        globeView.setOnTapListener(this::onMapTap);

        // Map
        effect(() -> {
            var markers = switch (mode.get()) {
                case MODE_CITIES -> MapRenderer.MARKERS_CITIES;
                case MODE_AIRPORTS -> MapRenderer.MARKERS_AIRPORTS;
                default -> MapRenderer.MARKERS_NONE;
            };
            mapView.setShowRegions(mode.get() == MODE_REGIONS);
            mapView.setMarkers(markers);
            globeView.setShowRegions(mode.get() == MODE_REGIONS);
            globeView.setMarkers(markers);
        });
        effect(() -> {
            places.version();
            var style = mode.get() == MODE_TIMELINE ? timelineStyle(renderer, timelineYear.get())
                                                    : renderer.statusStyle(places);
            mapView.setStyle(style);
            globeView.setStyle(style);
        });

        // Lists
        RecyclerView countriesList = findViewById(R.id.main_countries_list);
        var countriesAdapter = new CountriesAdapter(this, data, places,
            country -> startActivity(new Intent(this, CountryActivity.class).putExtra("country", country.code())));
        countriesList.setAdapter(countriesAdapter);
        effect(() -> {
            places.version();
            countriesAdapter.update(query.get(), filter.get());
        });

        RecyclerView tripsList = findViewById(R.id.main_trips_list);
        var tripsAdapter = new TripsAdapter(
            this, data, trip -> startActivity(new Intent(this, TripActivity.class).putExtra("trip", trip.id())));
        tripsList.setAdapter(tripsAdapter);
        var trips = computed(() -> {
            places.version();
            return places.getTrips();
        });
        effect(() -> tripsAdapter.submit(trips.get()));
        visible(findViewById(R.id.main_trips_empty), () -> trips.get().isEmpty());
        PassportView passport = findViewById(R.id.main_passport);
        effect(() -> {
            places.version();
            passport.update(data, places, Stats.compute(data, places, trips.get()));
        });
    }

    @Override
    public boolean onMenuItemClick(MenuItem item) {
        if (item.getItemId() == R.id.menu_options_profile) {
            showProfileDialog();
            return true;
        }
        if (item.getItemId() == R.id.menu_options_compare) {
            startActivity(new Intent(this, CompareActivity.class));
            return true;
        }
        if (item.getItemId() == R.id.menu_options_settings) {
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    private void onSettingsClosed() {
        if (oldLanguage != -1 && oldTheme != -1) {
            var languageChanged =
                Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
            if (languageChanged || oldTheme != settings.getTheme())
                handler.post(this::recreate);
        }
    }

    // MARK: Tabs
    private void openTab(int index) {
        batch(() -> {
            tab.set(index);
            if (index != TAB_PLACES)
                searchOpen.set(false);
        });
    }

    /// Adds a chip that sets the signal to its value and is selected while it has that value
    private void addChip(LinearLayout parent, int layout, String label, Signal<Integer> selected, int value) {
        var chip = (TextView)LayoutInflater.from(this).inflate(layout, parent, false);
        chip.setText(label);
        chip.setOnClickListener(view -> selected.set(value));
        bind(chip, View::setSelected, () -> selected.get() == value);
        parent.addView(chip);
    }

    // MARK: Map
    private void onMapTap(float x, float y, float screenX, float screenY) {
        var data = this.data;
        if (data == null)
            return;
        var mode = this.mode.get();
        var globe = globeShown.get();
        if (mode == MODE_CITIES || mode == MODE_AIRPORTS) {
            var marker = globe ? globeView.findMarker(screenX, screenY) : mapView.findMarker(screenX, screenY);
            if (marker != null)
                toggle(marker.type(), marker.code(), marker.label(), marker.country());
            return;
        }
        if (mode == MODE_REGIONS) {
            var region = data.findRegion(x, y, null);
            if (region != null) {
                toggle(Place.TYPE_REGION, region.code(), region.name(this), region.country());
                return;
            }
        }
        var scale = globe ? globeView.getScale() : mapView.getScale();
        var country = data.findCountry(x, y, 12 * getResources().getDisplayMetrics().density / scale);
        if (country != null)
            showCountryDialog(country);
    }

    /// Toggles a region, city or airport between visited and not visited, with undo
    private void toggle(int type, String code, String name, String country) {
        var oldStatus = places.getStatus(type, code);
        var oldCountryStatus = places.getStatus(Place.TYPE_COUNTRY, country);
        var visited = oldStatus == Place.STATUS_NONE;
        places.setStatus(type, code, visited ? Place.STATUS_VISITED : Place.STATUS_NONE, country);
        Snackbar
            .make(mapView, getString(visited ? R.string.main_visited_message : R.string.main_not_visited_message, name),
                Snackbar.LENGTH_SHORT)
            .setAction(R.string.main_undo_button,
                view -> {
                    places.setStatus(type, code, oldStatus, null);
                    places.setStatus(Place.TYPE_COUNTRY, country, oldCountryStatus, null);
                })
            .show();
    }

    private void showCountryDialog(MapData.Country country) {
        var statuses = getResources().getStringArray(R.array.statuses);
        new AlertDialog.Builder(this)
            .setTitle(country.flag() + " " + country.name(this))
            .setSingleChoiceItems(statuses, places.getStatus(Place.TYPE_COUNTRY, country.code()),
                (dialog, which) -> {
                    dialog.dismiss();
                    places.setStatus(Place.TYPE_COUNTRY, country.code(), which, null);
                })
            .setNeutralButton(R.string.main_country_details_button,
                (dialog, which)
                    -> startActivity(new Intent(this, CountryActivity.class).putExtra("country", country.code())))
            .show();
    }

    // MARK: Timeline
    /// In timeline mode the countries are colored by the year of their first visit
    private MapRenderer.Style timelineStyle(MapRenderer renderer, int year) {
        return country -> {
            var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
            var placeYear = place != null ? place.year() : null;
            if (place == null || placeYear == null || !place.isVisited() || placeYear > year)
                return renderer.landColor;
            return placeYear == year ? renderer.regionColor : renderer.visitedColor;
        };
    }
}

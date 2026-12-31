/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.activities;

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
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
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
    private final Runnable onPlacesChange = this::updatePlaces;
    private final Runnable timelineStep = new Runnable() {
        @Override
        public void run() {
            if (timelineSeek.getProgress() >= timelineSeek.getMax()) {
                setTimelinePlaying(false);
                return;
            }
            timelineSeek.setProgress(timelineSeek.getProgress() + 1);
            handler.postDelayed(this, TIMELINE_STEP);
        }
    };

    private @SuppressWarnings({"null", "NullAway.Init"}) Places places;
    private @SuppressWarnings({"null", "NullAway.Init"}) ViewFlipper viewFlipper;
    private @SuppressWarnings({"null", "NullAway.Init"}) ScrollView noDataPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) BottomNavigationView bottomNavigation;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) GlobeView globeView;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout modesList;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout filtersList;
    private @SuppressWarnings({"null", "NullAway.Init"}) View timelineBar;
    private @SuppressWarnings({"null", "NullAway.Init"}) SeekBar timelineSeek;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton timelinePlayButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView timelineLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView title;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText searchInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton searchButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton globeButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton shareButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) OnBackPressedCallback backCallback;
    private @Nullable MapData data;
    private @Nullable CountriesAdapter countriesAdapter;
    private @Nullable TripsAdapter tripsAdapter;
    private int tab = TAB_MAP;
    private int mode = MODE_COUNTRIES;
    private int filter = CountriesAdapter.FILTER_ALL;
    private boolean timelinePlaying = false;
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
        modesList = findViewById(R.id.main_modes);
        filtersList = findViewById(R.id.main_filters);
        timelineBar = findViewById(R.id.main_timeline);
        timelineSeek = findViewById(R.id.main_timeline_seek);
        timelinePlayButton = findViewById(R.id.main_timeline_play_button);
        timelineLabel = findViewById(R.id.main_timeline_label);

        // App bar
        title = findViewById(R.id.main_title);
        searchInput = findViewById(R.id.main_search_input);
        searchButton = findViewById(R.id.main_search_button);
        globeButton = findViewById(R.id.main_globe_button);
        shareButton = findViewById(R.id.main_share_button);
        searchButton.setOnClickListener(view -> setSearchOpen(searchInput.getVisibility() != View.VISIBLE));
        searchInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                updateCountries();
            }
        });
        globeButton.setOnClickListener(view -> setGlobeShown(!isGlobeShown()));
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
        backCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                if (searchInput.getVisibility() == View.VISIBLE)
                    setSearchOpen(false);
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

        // Map modes and place filters
        var modes = getResources().getStringArray(R.array.map_modes);
        for (var i = 0; i < modes.length; i++) {
            var index = i;
            addChip(modesList, R.layout.item_chip_elevated, modes[i], view -> setMode(index));
        }
        addChip(filtersList, R.layout.item_chip, getString(R.string.places_filter_all),
            view -> setFilter(CountriesAdapter.FILTER_ALL));
        var statuses = getResources().getStringArray(R.array.statuses);
        for (var status :
            new int[] {Place.STATUS_VISITED, Place.STATUS_LIVED, Place.STATUS_WISHLIST, Place.STATUS_NONE}) {
            addChip(filtersList, R.layout.item_chip, statuses[status], view -> setFilter(status));
        }

        // Timeline
        timelinePlayButton.setOnClickListener(view -> {
            if (!timelinePlaying && timelineSeek.getProgress() >= timelineSeek.getMax())
                timelineSeek.setProgress(0);
            setTimelinePlaying(!timelinePlaying);
        });
        timelineSeek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                updateTimeline();
            }

            @Override
            public void onStartTrackingTouch(SeekBar seekBar) {
                setTimelinePlaying(false);
            }

            @Override
            public void onStopTrackingTouch(SeekBar seekBar) {}
        });

        if (savedInstanceState != null) {
            tab = savedInstanceState.getInt("tab", TAB_MAP);
            mode = savedInstanceState.getInt("mode", MODE_COUNTRIES);
            filter = savedInstanceState.getInt("filter", CountriesAdapter.FILTER_ALL);
            setGlobeShown(savedInstanceState.getBoolean("globe"));
        }
        openTab(tab);
        setFilter(filter);

        loadMapData(this::onDataLoaded);
        places.addListener(onPlacesChange);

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
    protected void onDestroy() {
        super.onDestroy();
        handler.removeCallbacks(timelineStep);
        places.removeListener(onPlacesChange);
    }

    @Override
    public void onSaveInstanceState(Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        savedInstanceState.putInt("tab", tab);
        savedInstanceState.putInt("mode", mode);
        savedInstanceState.putInt("filter", filter);
        savedInstanceState.putBoolean("globe", isGlobeShown());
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

        RecyclerView countriesList = findViewById(R.id.main_countries_list);
        var countriesAdapter = new CountriesAdapter(this, data, places,
            country -> startActivity(new Intent(this, CountryActivity.class).putExtra("country", country.code())));
        this.countriesAdapter = countriesAdapter;
        countriesList.setAdapter(countriesAdapter);

        RecyclerView tripsList = findViewById(R.id.main_trips_list);
        var tripsAdapter = new TripsAdapter(
            this, data, trip -> startActivity(new Intent(this, TripActivity.class).putExtra("trip", trip.id())));
        this.tripsAdapter = tripsAdapter;
        tripsList.setAdapter(tripsAdapter);

        setMode(mode);
        updatePlaces();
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
        tab = index;
        viewFlipper.setDisplayedChild(index);
        bottomNavigation.setSelectedItemId(TAB_ITEMS[index]);
        if (index != TAB_PLACES)
            setSearchOpen(false);
        searchButton.setVisibility(index == TAB_PLACES ? View.VISIBLE : View.GONE);
        globeButton.setVisibility(index == TAB_MAP ? View.VISIBLE : View.GONE);
        findViewById(R.id.main_filters_scroll).setVisibility(index == TAB_PLACES ? View.VISIBLE : View.GONE);
        title.setText(getResources().getStringArray(R.array.tab_titles)[index]);
        backCallback.setEnabled(index != TAB_MAP);
    }

    private void setSearchOpen(boolean open) {
        var inputMethodManager = getSystemService(InputMethodManager.class);
        searchInput.setVisibility(open ? View.VISIBLE : View.GONE);
        title.setVisibility(open ? View.GONE : View.VISIBLE);
        searchButton.setImageResource(open ? R.drawable.ic_close : R.drawable.ic_magnify);
        if (open) {
            searchInput.requestFocus();
            inputMethodManager.showSoftInput(searchInput, 0);
        } else {
            searchInput.setText("");
            inputMethodManager.hideSoftInputFromWindow(searchInput.getWindowToken(), 0);
        }
        backCallback.setEnabled(open || tab != TAB_MAP);
    }

    private void addChip(LinearLayout parent, int layout, String label, View.OnClickListener listener) {
        var chip = (TextView)LayoutInflater.from(this).inflate(layout, parent, false);
        chip.setText(label);
        chip.setOnClickListener(listener);
        parent.addView(chip);
    }

    private static void selectChip(ViewGroup parent, int index) {
        for (var i = 0; i < parent.getChildCount(); i++)
            parent.getChildAt(i).setSelected(i == index);
    }

    // MARK: Map
    private void setMode(int mode) {
        this.mode = mode;
        selectChip(modesList, mode);
        setTimelinePlaying(false);
        timelineBar.setVisibility(mode == MODE_TIMELINE ? View.VISIBLE : View.GONE);
        var markers = mode == MODE_CITIES ? MapRenderer.MARKERS_CITIES
            : mode == MODE_AIRPORTS       ? MapRenderer.MARKERS_AIRPORTS
                                          : MapRenderer.MARKERS_NONE;
        mapView.setShowRegions(mode == MODE_REGIONS);
        mapView.setMarkers(markers);
        globeView.setShowRegions(mode == MODE_REGIONS);
        globeView.setMarkers(markers);
        updateTimeline();
    }

    private void onMapTap(float x, float y, float screenX, float screenY) {
        var data = this.data;
        if (data == null)
            return;
        if (mode == MODE_CITIES || mode == MODE_AIRPORTS) {
            var marker = isGlobeShown() ? globeView.findMarker(screenX, screenY) : mapView.findMarker(screenX, screenY);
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
        var scale = isGlobeShown() ? globeView.getScale() : mapView.getScale();
        var country = data.findCountry(x, y, 12 * getResources().getDisplayMetrics().density / scale);
        if (country != null)
            showCountryDialog(country);
    }

    private void setGlobeShown(boolean shown) {
        globeView.setVisibility(shown ? View.VISIBLE : View.GONE);
        mapView.setVisibility(shown ? View.GONE : View.VISIBLE);
        globeButton.setImageResource(shown ? R.drawable.ic_map : R.drawable.ic_earth);
    }

    private boolean isGlobeShown() {
        return globeView.getVisibility() == View.VISIBLE;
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
    private void setTimelinePlaying(boolean playing) {
        timelinePlaying = playing;
        timelinePlayButton.setImageResource(playing ? R.drawable.ic_pause : R.drawable.ic_play);
        handler.removeCallbacks(timelineStep);
        if (playing)
            handler.postDelayed(timelineStep, TIMELINE_STEP);
    }

    /// In timeline mode the countries are colored by the year of their first visit
    private void updateTimeline() {
        var data = this.data;
        if (data == null)
            return;
        var renderer = mapView.getRenderer();
        if (mode != MODE_TIMELINE) {
            mapView.setStyle(renderer.statusStyle(places));
            globeView.setStyle(renderer.statusStyle(places));
            return;
        }
        var currentYear = LocalDate.now(ZoneId.systemDefault()).getYear();
        var timelineStart = currentYear;
        for (var place : places.getPlaces(Place.TYPE_COUNTRY)) {
            var year = place.year();
            if (year != null && place.isVisited())
                timelineStart = Math.min(timelineStart, year);
        }
        timelineSeek.setMax(currentYear - timelineStart);
        var year = timelineStart + timelineSeek.getProgress();
        var count = 0;
        for (var place : places.getPlaces(Place.TYPE_COUNTRY)) {
            var placeYear = place.year();
            if (placeYear != null && place.isVisited() && placeYear <= year)
                count++;
        }
        timelineLabel.setText(getResources().getQuantityString(R.plurals.main_timeline_label, count, year, count));
        MapRenderer.Style style = country -> {
            var place = places.getPlace(Place.TYPE_COUNTRY, country.code());
            var placeYear = place != null ? place.year() : null;
            if (place == null || placeYear == null || !place.isVisited() || placeYear > year)
                return renderer.landColor;
            return placeYear == year ? renderer.regionColor : renderer.visitedColor;
        };
        mapView.setStyle(style);
        globeView.setStyle(style);
    }

    // MARK: Lists
    private void setFilter(int filter) {
        this.filter = filter;
        var index = switch (filter) {
            case Place.STATUS_VISITED -> 1;
            case Place.STATUS_LIVED -> 2;
            case Place.STATUS_WISHLIST -> 3;
            case Place.STATUS_NONE -> 4;
            default -> 0;
        };
        selectChip(filtersList, index);
        updateCountries();
    }

    private void updateCountries() {
        if (countriesAdapter != null)
            countriesAdapter.update(searchInput.getText().toString(), filter);
    }

    private void updatePlaces() {
        var data = this.data;
        if (data == null)
            return;
        mapView.invalidate();
        globeView.invalidate();
        updateTimeline();
        updateCountries();
        var trips = places.getTrips();
        if (tripsAdapter != null)
            tripsAdapter.setTrips(trips);
        findViewById(R.id.main_trips_empty).setVisibility(trips.isEmpty() ? View.VISIBLE : View.GONE);
        PassportView passport = findViewById(R.id.main_passport);
        passport.update(data, places, Stats.compute(data, places, trips));
    }
}

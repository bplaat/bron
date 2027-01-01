/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.coinlist.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.function.UnaryOperator;
import java.util.stream.Collectors;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.widget.ImageButton;
import android.widget.PopupMenu;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.RecyclerView;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.coinlist.R;
import nl.plaatsoft.coinlist.components.CoinsAdapter;
import nl.plaatsoft.coinlist.components.GlobalInfoAdapter;
import nl.plaatsoft.coinlist.models.Coin;
import nl.plaatsoft.coinlist.models.GlobalData;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int REFRESH_TIMEOUT = 60 * 1000;
    private static final List<Coin> PLACEHOLDER_COINS = Collections.nCopies(100, Coin.PLACEHOLDER);

    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final Handler handler = new Handler(Looper.getMainLooper());

    private @SuppressWarnings("null") SwipeRefreshLayout swipeRefresh;
    private @SuppressWarnings("null") GlobalInfoAdapter globalInfoAdapter;
    private @SuppressWarnings("null") CoinsAdapter coinsAdapter;

    private final Signal<List<Coin>> coins = signal(PLACEHOLDER_COINS);
    private final Signal<Boolean> starredOnly = signal(false);
    private @Nullable FetchDataTask globalInfoTask;
    private @Nullable FetchDataTask coinsTask;
    private int oldCurrency = -1;
    private int oldLanguage = -1;
    private int oldTheme = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        RecyclerView coinsList = findViewById(R.id.main_coins_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), coinsList);

        // Starred button
        starredOnly.set(settings.getStarredOnly());
        ImageButton starredButton = findViewById(R.id.main_starred_button);
        bind(starredButton, View::setSelected, starredOnly);
        starredButton.setOnClickListener(view -> {
            starredOnly.set(!starredOnly.get());
            settings.setStarredOnly(starredOnly.get());
        });

        // Refresh button
        findViewById(R.id.main_refresh_button).setOnClickListener(view -> refresh());

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Pull to refresh
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnRefreshListener(this::refresh);

        // Coins list
        globalInfoAdapter = new GlobalInfoAdapter(settings, this::refresh);
        coinsAdapter = new CoinsAdapter(
            settings, coin -> updateCoin(coin.id(), Coin::withNextVisibleStat), coin -> toggleStarred(coin.id()));
        coinsList.setItemAnimator(null);
        coinsList.setAdapter(new ConcatAdapter(globalInfoAdapter, coinsAdapter));
        var visibleCoins =
            computed(()
                         -> starredOnly.get() ? coins.get()
                                                    .stream()
                                                    .filter(coin -> coin.isPlaceholder() || coin.starred())
                                                    .collect(Collectors.toList())
                                              : coins.get());
        effect(() -> coinsAdapter.submit(visibleCoins.get()));
        visible(findViewById(R.id.main_coins_empty), () -> visibleCoins.get().isEmpty());

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/coinlist/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/coinlist/v%s");
    }

    @Override
    public void onResume() {
        super.onResume();
        var time = System.currentTimeMillis();
        fetchGlobalInfo(time - settings.getGlobalLoadTime() < REFRESH_TIMEOUT);
        fetchCoins(time - settings.getCoinsLoadTime() < REFRESH_TIMEOUT);
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_settings) {
            oldCurrency = settings.getCurrency();
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    // Runs before onResume, which then fetches the data again
    private void onSettingsClosed() {
        // The activity can be recreated while the settings are open
        if (oldCurrency == -1)
            return;
        if (oldCurrency != settings.getCurrency()) {
            settings.setGlobalLoadTime(0);
            settings.setCoinsLoadTime(0);
            globalInfoAdapter.setData(null);
            coins.set(PLACEHOLDER_COINS);
        }

        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        if (languageChanged || oldTheme != settings.getTheme())
            handler.post(() -> recreate());
        oldCurrency = oldLanguage = oldTheme = -1;
    }

    // Look up the coin by id, the adapter can still hold an older copy before its diff is applied
    private void updateCoin(String id, UnaryOperator<Coin> update) {
        coins.set(coins.get()
                .stream()
                .map(coin -> coin.id().equals(id) ? update.apply(coin) : coin)
                .collect(Collectors.toList()));
    }

    private void toggleStarred(String id) {
        var starredIds = getStarredIds();
        var starred = !starredIds.remove(id);
        if (starred)
            starredIds.add(id);
        settings.setStarredCoins(new JSONArray(starredIds));
        updateCoin(id, coin -> coin.starred() == starred ? coin : coin.withToggledStarred());
    }

    private Set<String> getStarredIds() {
        var starredCoins = settings.getStarredCoins();
        var starredIds = new HashSet<String>();
        for (var i = 0; i < starredCoins.length(); i++)
            starredIds.add(starredCoins.optString(i));
        return starredIds;
    }

    private void refresh() {
        fetchGlobalInfo(false);
        fetchCoins(false);
    }

    private void fetchGlobalInfo(boolean loadFromCache) {
        if (globalInfoTask != null)
            globalInfoTask.cancel();
        globalInfoTask =
            FetchDataTask.with(this)
                .load("https://api.coingecko.com/api/v3/global")
                .loadFromCache(loadFromCache)
                .saveToCache(true)
                .then(
                    data
                    -> {
                        try {
                            var jsonData =
                                new JSONObject(new String(data, StandardCharsets.UTF_8)).getJSONObject("data");
                            globalInfoAdapter.setData(GlobalData.fromJSON(jsonData, settings.getCurrencyName()));
                            if (!loadFromCache)
                                settings.setGlobalLoadTime(System.currentTimeMillis());
                        } catch (JSONException exception) {
                            Log.e(getPackageName(), "Can't parse global data", exception);
                        }
                    },
                    exception -> Log.e(getPackageName(), "Can't fetch global data", exception))
                .fetch();
    }

    private void fetchCoins(boolean loadFromCache) {
        if (coinsTask != null)
            coinsTask.cancel();
        coinsTask =
            FetchDataTask.with(this)
                .load("https://api.coingecko.com/api/v3/coins/markets?vs_currency=" + settings.getCurrencyName())
                .loadFromCache(loadFromCache)
                .saveToCache(true)
                .then(
                    data
                    -> {
                        swipeRefresh.setRefreshing(false);
                        try {
                            var jsonCoins = new JSONArray(new String(data, StandardCharsets.UTF_8));
                            var starredIds = getStarredIds();
                            var newCoins = new ArrayList<Coin>();
                            for (var i = 0; i < jsonCoins.length(); i++) {
                                var jsonCoin = jsonCoins.getJSONObject(i);
                                newCoins.add(Coin.fromJSON(jsonCoin, starredIds.contains(jsonCoin.getString("id"))));
                            }
                            coins.set(newCoins);
                            if (!loadFromCache)
                                settings.setCoinsLoadTime(System.currentTimeMillis());
                        } catch (JSONException exception) {
                            Log.e(getPackageName(), "Can't parse coins data", exception);
                        }
                    },
                    exception -> {
                        swipeRefresh.setRefreshing(false);
                        Log.e(getPackageName(), "Can't fetch coins data", exception);
                    })
                .fetch();
    }
}

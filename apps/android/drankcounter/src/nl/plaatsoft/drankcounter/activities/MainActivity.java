/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.activities;

import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.MenuItem;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.drankcounter.DrinkDatabaseHelper;
import nl.plaatsoft.drankcounter.R;
import nl.plaatsoft.drankcounter.WidgetProvider;
import nl.plaatsoft.drankcounter.components.DrinkAdapter;
import nl.plaatsoft.drankcounter.components.DrinkButtonsAdapter;
import nl.plaatsoft.drankcounter.models.Drink;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());

    private Handler handler = new Handler(Looper.getMainLooper());
    private int oldLanguage = -1;
    private int oldTheme = -1;

    private final Signal<List<Drink>> drinks = signal(List.of());
    private final Signal<List<Drink>> todaysDrinks = signal(List.of());
    private DrinkDatabaseHelper dbHelper;
    private DrinkAdapter drinkAdapter;
    private DrinkButtonsAdapter drinkButtonsAdapter;
    private TextView emptyText;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        // Initialize database
        dbHelper = new DrinkDatabaseHelper(this);

        // Setup list with drink buttons as scrollable header
        emptyText = findViewById(R.id.main_empty_list);
        drinkButtonsAdapter = new DrinkButtonsAdapter(this::addDrink);
        drinkAdapter = new DrinkAdapter(this, this::deleteDrink);

        RecyclerView drinkList = findViewById(R.id.main_drink_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), drinkList);
        drinkList.setAdapter(new ConcatAdapter(drinkButtonsAdapter, drinkAdapter));
        visible(emptyText, () -> drinks.get().isEmpty());
        effect(() -> drinkAdapter.setDrinks(drinks.get()));
        effect(() -> drinkButtonsAdapter.setTodaysDrinks(todaysDrinks.get()));

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/drankcounter/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/drankcounter/v%s");
    }

    private void addDrink(int type) {
        dbHelper.insertDrink(type, System.currentTimeMillis() / 1000);
        refreshDrinkList();
    }

    private void deleteDrink(Drink drink) {
        dbHelper.deleteDrink(drink.id());
        refreshDrinkList();

        Snackbar.make(emptyText, R.string.main_drink_deleted, Snackbar.LENGTH_LONG)
            .setAction(R.string.main_undo_button,
                view -> {
                    dbHelper.restoreDrink(drink);
                    refreshDrinkList();
                })
            .show();
    }

    @Override
    protected void onResume() {
        super.onResume();
        refreshDrinkList();
    }

    private void refreshDrinkList() {
        batch(() -> {
            drinks.set(dbHelper.getAllDrinks());
            todaysDrinks.set(dbHelper.getTodaysDrinks());
        });

        WidgetProvider.updateAllWidgets(this);
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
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
            var themeChanged = oldTheme != settings.getTheme();
            if (languageChanged || themeChanged) {
                handler.post(() -> recreate());
            }
        }
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        if (dbHelper != null) {
            dbHelper.close();
        }
    }
}

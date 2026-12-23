/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.drankcounter.activities;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.alerts.RatingAlert;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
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
        var drinks = dbHelper.getAllDrinks();
        emptyText.setVisibility(drinks.isEmpty() ? View.VISIBLE : View.GONE);
        drinkAdapter.setDrinks(drinks);
        drinkButtonsAdapter.setTodaysDrinks(dbHelper.getTodaysDrinks());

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

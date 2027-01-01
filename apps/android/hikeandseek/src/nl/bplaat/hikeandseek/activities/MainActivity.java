/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.activities;

import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.Scanner;
import nl.bplaat.hikeandseek.Sheets;
import nl.bplaat.hikeandseek.components.SheetsAdapter;
import nl.bplaat.hikeandseek.models.Sheet;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

/// The saved sheets
public class MainActivity extends BaseActivity {
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());

    private final Signal<List<Sheet>> sheets = signal(List.of());
    private final SheetsAdapter adapter = new SheetsAdapter(sheet -> SheetActivity.open(this, sheet.id));
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView list;
    private int oldLanguage = -1;
    private int oldTheme = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        list = findViewById(R.id.main_sheets_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), list);
        list.setAdapter(adapter);
        effect(() -> adapter.submit(sheets.get()));
        visible(list, () -> !sheets.get().isEmpty());
        visible(findViewById(R.id.main_empty_page), () -> sheets.get().isEmpty());

        View scanButton = findViewById(R.id.main_scan_button);
        scanButton.setOnClickListener(view -> ScanActivity.open(this, 0));
        if (!Scanner.isAvailable(this)) {
            scanButton.setVisibility(View.GONE);
            ((TextView)findViewById(R.id.main_empty_title)).setText(R.string.main_no_models_title);
            ((TextView)findViewById(R.id.main_empty_description)).setText(R.string.main_no_models_description);
        }

        findViewById(R.id.main_options_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(item -> {
                oldLanguage = settings.getLanguage();
                oldTheme = settings.getTheme();
                settingsLauncher.launch(new Intent(this, SettingsActivity.class));
                return true;
            });
            optionsMenu.show();
        });

        UpdateAlert.checkAndShow(this, scanButton,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/hikeandseek/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/hikeandseek/v%s");
    }

    @Override
    protected void onResume() {
        super.onResume();
        sheets.set(Sheets.get(this).getAll());
    }

    private void onSettingsClosed() {
        if (oldLanguage != -1 && oldTheme != -1) {
            var languageChanged =
                Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
            if (languageChanged || oldTheme != settings.getTheme())
                list.post(this::recreate);
        }
    }
}

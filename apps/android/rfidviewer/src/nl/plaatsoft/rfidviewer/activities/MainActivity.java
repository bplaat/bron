/*
 * Copyright (c) 2021-2024 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.rfidviewer.activities;

import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.Arrays;
import java.util.Objects;

import android.app.PendingIntent;
import android.content.Intent;
import android.content.IntentFilter;
import android.nfc.NfcAdapter;
import android.nfc.Tag;
import android.nfc.tech.MifareClassic;
import android.nfc.tech.NfcA;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MenuItem;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.content.IntentCompat;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.rfidviewer.R;
import nl.plaatsoft.rfidviewer.tasks.MifareReadTask;

import org.jspecify.annotations.NonNull;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int PENDING_INTENT_REQUEST_CODE = 0;
    private static final int PAGE_LANDING = 0;
    private static final int PAGE_READING = 1;
    private static final int PAGE_DATA = 2;
    private static final int PAGE_ERROR = 3;

    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            // When a Mifare task is running cancel it
            if (page.get() == PAGE_READING && mifareReadTask != null)
                mifareReadTask.cancel();
            page.set(PAGE_LANDING);
        }
    };

    private final Signal<Integer> page = signal(PAGE_LANDING);
    private final Signal<String> dataOutput = signal("");

    private final Handler handler = new Handler(Looper.getMainLooper());
    private int oldLanguage = -1;
    private int oldTheme = -1;

    private @Nullable MifareReadTask mifareReadTask;
    private @Nullable NfcAdapter nfcAdapter;
    private @Nullable PendingIntent pendingIntent;
    private @NonNull IntentFilter[] intentFiltersArray = new IntentFilter[0];
    private @NonNull String[][] techListsArray = new String[0][0];

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_main);
        ScrollView landingPage = findViewById(R.id.main_landing_page);
        ScrollView readingPage = findViewById(R.id.main_reading_page);
        ScrollView dataPage = findViewById(R.id.main_data_page);
        ScrollView errorPage = findViewById(R.id.main_error_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), landingPage, readingPage, dataPage, errorPage);
        visible(landingPage, () -> page.get() == PAGE_LANDING);
        visible(readingPage, () -> page.get() == PAGE_READING);
        visible(dataPage, () -> page.get() == PAGE_DATA);
        visible(errorPage, () -> page.get() == PAGE_ERROR);
        text(findViewById(R.id.main_data_output_label), dataOutput);
        effect(() -> backCallback.setEnabled(page.get() != PAGE_LANDING));

        // Write button
        findViewById(R.id.main_write_button).setOnClickListener(view -> {
            startActivity(new Intent(this, WriteActivity.class));
        });

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Variables for NFC foreground intent dispatch
        nfcAdapter = NfcAdapter.getDefaultAdapter(this);
        if (nfcAdapter != null) {
            pendingIntent = PendingIntent.getActivity(this, PENDING_INTENT_REQUEST_CODE,
                new Intent(this, getClass()).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_MUTABLE);
            intentFiltersArray = new IntentFilter[] {new IntentFilter(NfcAdapter.ACTION_TECH_DISCOVERED)};
            techListsArray = new String[][] {new String[] {NfcA.class.getName(), MifareClassic.class.getName()}};
        }

        // Pass intent of to intent handler
        var intent = getIntent();
        if (intent != null)
            onNewIntent(intent);

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/rfidviewer/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/rfidviewer/v%s");
    }

    @Override
    public void onResume() {
        super.onResume();
        if (nfcAdapter != null)
            nfcAdapter.enableForegroundDispatch(this, pendingIntent, intentFiltersArray, techListsArray);
    }

    @Override
    public void onPause() {
        super.onPause();
        if (nfcAdapter != null)
            nfcAdapter.disableForegroundDispatch(this);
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
    public void onNewIntent(@SuppressWarnings("null") Intent intent) {
        super.onNewIntent(intent);

        // Handle new incoming RFID tag messages
        if (NfcAdapter.ACTION_TECH_DISCOVERED.equals(intent.getAction())) {
            var tag = Objects.requireNonNull(IntentCompat.getParcelableExtra(intent, NfcAdapter.EXTRA_TAG, Tag.class));

            // Create an output string add uid line
            var sb = new StringBuilder();
            sb.append("Tag UID: ");
            var uid = tag.getId();
            for (var i = 0; i < uid.length; i++) {
                sb.append(String.format("%02x", uid[i]));
                sb.append(i < uid.length - 1 ? " " : "\n");
            }

            // Check if tag is Mifare Classic
            if (Arrays.asList(tag.getTechList()).contains(MifareClassic.class.getName())) {
                page.set(PAGE_READING);

                // Read Mifare Classic tag async
                var mfc = MifareClassic.get(tag);
                mifareReadTask = MifareReadTask.with(this, mfc)
                                     .then(
                                         data
                                         -> {
                                             try {
                                                 // Generate output lines
                                                 sb.append("Mifare Classic (" + data.length + " bytes):\n\n");
                                                 for (var i = 0; i < mfc.getSize() / 16; i++) {
                                                     sb.append("Block " + i + ":\n");
                                                     // First half off the block
                                                     for (var j = 0; j < 8; j++) {
                                                         sb.append(String.format("%02x ", data[i * 16 + j]));
                                                     }
                                                     sb.append(" ");
                                                     for (var j = 0; j < 8; j++) {
                                                         sb.append(formatAscii(data[i * 16 + j]));
                                                         sb.append(j < 8 - 1 ? " " : "\n");
                                                     }

                                                     // Second half off the block
                                                     for (var j = 0; j < 8; j++) {
                                                         sb.append(String.format("%02x ", data[i * 16 + 8 + j]));
                                                     }
                                                     sb.append(" ");
                                                     for (var j = 0; j < 8; j++) {
                                                         sb.append(formatAscii(data[i * 16 + 8 + j]));
                                                         sb.append(j < 8 - 1 ? " " : "\n");
                                                     }
                                                 }

                                                 // Set lines in data output label and show data page
                                                 showData(sb.toString());
                                             } catch (Exception exception) {
                                                 Log.e(getPackageName(), "Can't read Mifare Classic tag", exception);
                                             }
                                         },
                                         exception -> {
                                             Log.e(getPackageName(), "Can't read Mifare Classic tag", exception);
                                             page.set(PAGE_ERROR);
                                         })
                                     .read();
            } else {
                // Not an Mifare Classic tag print techs list, set data output string and show
                // data page
                sb.append("Not Mifare Classic: " + String.join(",", tag.getTechList()));
                showData(sb.toString());
            }
        }
    }

    private void showData(String output) {
        batch(() -> {
            dataOutput.set(output);
            page.set(PAGE_DATA);
        });
    }

    private static char formatAscii(byte value) {
        return value >= ' ' && value <= '~' ? (char)value : '.';
    }
}

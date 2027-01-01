/*
 * Copyright (c) 2021-2024 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.rfidviewer.activities;

import static nl.plaatsoft.android.signals.Bindings.visible;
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
import android.os.Bundle;
import android.util.Log;
import android.widget.EditText;
import android.widget.ScrollView;
import androidx.activity.OnBackPressedCallback;
import androidx.core.content.IntentCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.rfidviewer.R;
import nl.plaatsoft.rfidviewer.tasks.MifareWriteTask;

import org.jspecify.annotations.NonNull;
import org.jspecify.annotations.Nullable;

public class WriteActivity extends BaseActivity {
    private static final int PENDING_INTENT_REQUEST_CODE = 1;
    private static final int PAGE_FORM = 0;
    private static final int PAGE_WAITING = 1;
    private static final int PAGE_WRITING = 2;
    private static final int PAGE_SUCCESS = 3;
    private static final int PAGE_ERROR = 4;

    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            // When a Mifare task is running cancel it
            if (page.get() == PAGE_WRITING && mifareWriteTask != null)
                mifareWriteTask.cancel();
            page.set(PAGE_FORM);
        }
    };

    // A tag is written when it comes in on the waiting page
    private final Signal<Integer> page = signal(PAGE_FORM);

    private @Nullable NfcAdapter nfcAdapter;
    private @Nullable PendingIntent pendingIntent;
    private @NonNull IntentFilter[] intentFiltersArray = new IntentFilter[0];
    private @NonNull String[][] techListsArray = new String[0][0];
    private @Nullable MifareWriteTask mifareWriteTask;
    private int pendingBlockId;
    private byte[] pendingBlockData = new byte[16];

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_write);

        // Select all page views
        ScrollView formPage = findViewById(R.id.write_form_page);
        EditText formBlockIdInput = findViewById(R.id.write_form_block_id_input);
        EditText formDataAsciiInput = findViewById(R.id.write_form_data_ascii_input);
        EditText formDataHexInput = findViewById(R.id.write_form_data_hex_input);
        ScrollView waitingPage = findViewById(R.id.write_waiting_page);
        ScrollView writingPage = findViewById(R.id.write_writing_page);
        ScrollView successPage = findViewById(R.id.write_success_page);
        ScrollView errorPage = findViewById(R.id.write_error_page);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), formPage, waitingPage, writingPage, successPage, errorPage);
        visible(formPage, () -> page.get() == PAGE_FORM);
        visible(waitingPage, () -> page.get() == PAGE_WAITING);
        visible(writingPage, () -> page.get() == PAGE_WRITING);
        visible(successPage, () -> page.get() == PAGE_SUCCESS);
        visible(errorPage, () -> page.get() == PAGE_ERROR);
        effect(() -> backCallback.setEnabled(page.get() != PAGE_FORM));
        // Show the keyboard with focus on the block id input on the form page
        effect(() -> {
            var insetsController = WindowCompat.getInsetsController(getWindow(), formBlockIdInput);
            if (page.get() == PAGE_FORM) {
                formBlockIdInput.requestFocus();
                insetsController.show(WindowInsetsCompat.Type.ime());
            } else {
                insetsController.hide(WindowInsetsCompat.Type.ime());
            }
        });

        // Set back button click listener
        findViewById(R.id.write_back_button).setOnClickListener(view -> { finish(); });

        // Set write button click listener
        findViewById(R.id.write_form_button).setOnClickListener(view -> {
            try {
                pendingBlockId = Integer.parseInt(formBlockIdInput.getText().toString());

                Arrays.fill(pendingBlockData, (byte)0);
                var dataAscii = formDataAsciiInput.getText().toString();
                if (dataAscii.length() > 0) {
                    for (var i = 0; i < dataAscii.length(); i++) {
                        pendingBlockData[i] = (byte)dataAscii.charAt(i);
                    }
                }
                var dataHex = formDataHexInput.getText().toString();
                if (dataHex.length() > 0) {
                    for (var i = 0; i < dataHex.length(); i += 2) {
                        if (i / 2 < 16) {
                            pendingBlockData[i / 2] = (byte)((Character.digit(dataHex.charAt(i), 16) << 4)
                                | Character.digit(dataHex.charAt(i + 1), 16));
                        }
                    }
                }

                page.set(PAGE_WAITING);
            } catch (Exception exception) {
                Log.e(getPackageName(), "Can't parse input", exception);
            }
        });

        // Set write success button click listener
        findViewById(R.id.write_success_button).setOnClickListener(view -> {
            // Clear inputs
            formBlockIdInput.getText().clear();
            formDataAsciiInput.getText().clear();
            formDataHexInput.getText().clear();

            page.set(PAGE_FORM);
        });

        // Set write error button click listener
        findViewById(R.id.write_error_button).setOnClickListener(view -> page.set(PAGE_WAITING));

        // Variables for NFC foreground intent dispatch
        nfcAdapter = NfcAdapter.getDefaultAdapter(this);
        if (nfcAdapter != null) {
            pendingIntent = PendingIntent.getActivity(this, PENDING_INTENT_REQUEST_CODE,
                new Intent(this, getClass()).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_MUTABLE);
            intentFiltersArray = new IntentFilter[] {new IntentFilter(NfcAdapter.ACTION_TECH_DISCOVERED)};
            techListsArray = new String[][] {new String[] {NfcA.class.getName(), MifareClassic.class.getName()}};
        }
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
    public void onNewIntent(@SuppressWarnings("null") Intent intent) {
        super.onNewIntent(intent);

        // Handle new incoming RFID tag messages when a write is pending
        if (NfcAdapter.ACTION_TECH_DISCOVERED.equals(intent.getAction()) && page.get() == PAGE_WAITING) {
            var tag = Objects.requireNonNull(IntentCompat.getParcelableExtra(intent, NfcAdapter.EXTRA_TAG, Tag.class));

            // Check if tag is Mifare Classic
            if (Arrays.asList(tag.getTechList()).contains(MifareClassic.class.getName())) {
                page.set(PAGE_WRITING);

                // Write Mifare Classic tag async
                var mfc = MifareClassic.get(tag);
                mifareWriteTask = MifareWriteTask.with(this, mfc)
                                      .writeBlock(pendingBlockId, pendingBlockData)
                                      .then(()
                                                -> page.set(PAGE_SUCCESS),
                                          exception -> {
                                              Log.e(getPackageName(), "Can't write Mifare Classic tag", exception);
                                              page.set(PAGE_ERROR);
                                          })
                                      .write();
            }
        }
    }
}

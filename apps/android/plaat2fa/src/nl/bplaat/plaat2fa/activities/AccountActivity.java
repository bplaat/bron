/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.IOException;
import java.util.List;
import java.util.Locale;

import android.app.AlertDialog;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.plaat2fa.Native;
import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Sync;
import nl.bplaat.plaat2fa.Vault;
import nl.bplaat.plaat2fa.components.AccountIcon;
import nl.bplaat.plaat2fa.models.Account;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

/// Add or edit an account
public class AccountActivity extends BaseActivity {
    public static final String EXTRA_ID = "id";
    public static final String EXTRA_GROUP_ID = "group_id";

    private static final String[] TYPES = {Account.TYPE_TOTP, Account.TYPE_HOTP, Account.TYPE_STEAM};
    private static final String[] ALGORITHMS = {"sha1", "sha256", "sha512"};

    private final Signal<String> service = signal("");
    private final Signal<String> otpType = signal(Account.TYPE_TOTP);
    private final Signal<String> algorithm = signal(ALGORITHMS[0]);
    private final Signal<@Nullable String> groupId = signal(null);
    private final Signal<@Nullable String> icon = signal(null);
    private final Signal<@Nullable Integer> error = signal(null);
    private final ActivityResultLauncher<String[]> iconLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenDocument(), uri -> {
            if (uri == null)
                return;
            try {
                var icon = AccountIcon.fromImage(this, uri);
                if (icon == null) {
                    showError(R.string.account_error_icon);
                    return;
                }
                batch(() -> {
                    this.icon.set(icon);
                    error.set(null);
                });
            } catch (IOException | RuntimeException exception) {
                Log.e(getPackageName(), "Can't read icon", exception);
                showError(R.string.account_error_icon);
            }
        });

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;
    private @SuppressWarnings({"null", "NullAway.Init"}) Account account;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText accountInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText secretInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText digitsInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText periodInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText counterInput;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_account);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.account_scroll));
        vault = Vault.get(this);

        var id = getIntent().getStringExtra(EXTRA_ID);
        var existing = id != null ? vault.findAccount(id) : null;
        if (existing != null) {
            account = existing.copy();
        } else {
            account = new Account();
            account.groupId = getIntent().getStringExtra(EXTRA_GROUP_ID);
        }

        // App bar
        findViewById(R.id.account_back_button).setOnClickListener(view -> finish());
        ((TextView)findViewById(R.id.account_title))
            .setText(existing != null ? R.string.account_edit_title_label : R.string.account_create_title_label);
        var deleteButton = findViewById(R.id.account_delete_button);
        if (existing != null)
            deleteButton.setVisibility(View.VISIBLE);
        deleteButton.setOnClickListener(view -> confirmDelete());
        findViewById(R.id.account_save_button).setOnClickListener(view -> save());

        // Inputs
        EditText serviceInput = findViewById(R.id.account_service_input);
        accountInput = findViewById(R.id.account_account_input);
        secretInput = findViewById(R.id.account_secret_input);
        digitsInput = findViewById(R.id.account_digits_input);
        periodInput = findViewById(R.id.account_period_input);
        counterInput = findViewById(R.id.account_counter_input);
        service.set(account.service);
        otpType.set(account.otpType);
        algorithm.set(account.algorithm);
        groupId.set(account.groupId);
        icon.set(account.icon);
        input(serviceInput, service);
        accountInput.setText(account.account);
        secretInput.setText(account.secret);
        digitsInput.setText(String.valueOf(account.digits));
        periodInput.setText(String.valueOf(account.period));
        counterInput.setText(String.valueOf(account.counter));
        TextView letterView = findViewById(R.id.account_letter);
        ImageView iconView = findViewById(R.id.account_icon);
        effect(() -> AccountIcon.bind(letterView, iconView, service.get(), icon.get()));

        // Choices
        var typeNames = new String[] {getString(R.string.account_type_totp), getString(R.string.account_type_hotp),
            getString(R.string.account_type_steam)};
        findViewById(R.id.account_type_input)
            .setOnClickListener(
                view -> choose(R.string.account_type_button, typeNames, indexOf(TYPES, otpType.get()), which -> {
                    otpType.set(TYPES[which]);
                    if (TYPES[which].equals(Account.TYPE_STEAM))
                        digitsInput.setText(String.valueOf(Account.STEAM_DIGITS));
                }));
        text(findViewById(R.id.account_type_input), () -> typeNames[indexOf(TYPES, otpType.get())]);
        var algorithmNames = new String[ALGORITHMS.length];
        for (var i = 0; i < ALGORITHMS.length; i++)
            algorithmNames[i] = ALGORITHMS[i].toUpperCase(Locale.ROOT).replace("SHA", "SHA-");
        findViewById(R.id.account_algorithm_input)
            .setOnClickListener(view
                -> choose(R.string.account_algorithm_button, algorithmNames, indexOf(ALGORITHMS, algorithm.get()),
                    which -> algorithm.set(ALGORITHMS[which])));
        text(findViewById(R.id.account_algorithm_input),
            () -> algorithm.get().toUpperCase(Locale.ROOT).replace("SHA", "SHA-"));
        findViewById(R.id.account_group_input).setOnClickListener(view -> chooseGroup());
        text(findViewById(R.id.account_group_input), () -> {
            var group = vault.findGroup(groupId.get());
            return group != null ? group.name : getString(R.string.account_group_none);
        });
        findViewById(R.id.account_icon_input).setOnClickListener(view -> {
            if (icon.get() == null) {
                iconLauncher.launch(AccountIcon.mimeTypes());
                return;
            }
            var names = new String[] {getString(R.string.account_icon_choose), getString(R.string.account_icon_remove)};
            new AlertDialog.Builder(this)
                .setTitle(R.string.account_icon_button)
                .setItems(names,
                    (dialog, which) -> {
                        if (which == 0) {
                            iconLauncher.launch(AccountIcon.mimeTypes());
                        } else {
                            icon.set(null);
                        }
                    })
                .show();
        });
        text(findViewById(R.id.account_icon_input),
            () -> getText(icon.get() != null ? R.string.account_icon_custom : R.string.account_icon_none));

        // Steam codes always have five characters and only HOTP accounts have a counter
        var isSteam = computed(() -> otpType.get().equals(Account.TYPE_STEAM));
        var isHotp = computed(() -> otpType.get().equals(Account.TYPE_HOTP));
        visible(findViewById(R.id.account_algorithm_layout), () -> !isSteam.get());
        visible(findViewById(R.id.account_digits_layout), () -> !isSteam.get());
        visible(findViewById(R.id.account_period_layout), () -> !isHotp.get());
        visible(findViewById(R.id.account_counter_layout), isHotp);
        TextView errorLabel = findViewById(R.id.account_error_label);
        visible(errorLabel, () -> error.get() != null);
        text(errorLabel, () -> {
            var messageId = error.get();
            return messageId != null ? getText(messageId) : null;
        });
    }

    private interface OnChoose {
        void onChoose(int which);
    }

    private void choose(int titleId, String[] names, int selected, OnChoose onChoose) {
        new AlertDialog.Builder(this)
            .setTitle(titleId)
            .setSingleChoiceItems(names, selected,
                (dialog, which) -> {
                    dialog.dismiss();
                    onChoose.onChoose(which);
                })
            .show();
    }

    private void chooseGroup() {
        var groups = vault.getGroups();
        var names = new String[groups.size() + 1];
        names[0] = getString(R.string.account_group_none);
        var selected = 0;
        for (var i = 0; i < groups.size(); i++) {
            names[i + 1] = groups.get(i).name;
            if (groups.get(i).id.equals(groupId.get()))
                selected = i + 1;
        }
        choose(R.string.account_group_button, names, selected,
            which -> groupId.set(which == 0 ? null : groups.get(which - 1).id));
    }

    private void save() {
        // The form values go into the account first, the validation reads them from there
        account.otpType = otpType.get();
        account.algorithm = algorithm.get();
        account.groupId = groupId.get();
        account.icon = icon.get();
        var service = this.service.get().trim();
        var secret = Native.normalizeSecret(secretInput.getText().toString());
        var digits = parseNumber(digitsInput);
        var period = parseNumber(periodInput);
        var counter = parseNumber(counterInput);
        var isSteam = account.otpType.equals(Account.TYPE_STEAM);
        if (service.isEmpty()) {
            showError(R.string.account_error_service);
        } else if (secret == null) {
            showError(R.string.account_error_secret);
        } else if (!isSteam && (digits < 5 || digits > 10)) {
            showError(R.string.account_error_digits);
        } else if (!account.isHotp() && (period < 1 || period > 3600)) {
            showError(R.string.account_error_period);
        } else if (account.isHotp() && counter < 0) {
            showError(R.string.account_error_counter);
        } else {
            account.service = service;
            account.account = accountInput.getText().toString().trim();
            account.secret = secret;
            account.digits = isSteam ? Account.STEAM_DIGITS : (int)digits;
            if (!account.isHotp())
                account.period = (int)period;
            if (account.isHotp())
                account.counter = counter;
            if (vault.findAccount(account.id) != null)
                vault.saveAccount(account);
            else
                vault.addAccounts(List.of(account));
            Sync.run(this, null);
            finish();
        }
    }

    private void confirmDelete() {
        new AlertDialog.Builder(this)
            .setTitle(R.string.account_delete_alert_title_label)
            .setMessage(getString(R.string.account_delete_alert_message_label, account.service))
            .setPositiveButton(R.string.account_delete_alert_delete_button,
                (dialog, which) -> {
                    vault.deleteAccount(account);
                    Sync.run(this, null);
                    finish();
                })
            .setNegativeButton(R.string.account_delete_alert_cancel_button, null)
            .show();
    }

    private void showError(int messageId) {
        error.set(messageId);
    }

    private static long parseNumber(EditText input) {
        try {
            return Long.parseLong(input.getText().toString().trim());
        } catch (NumberFormatException exception) {
            return -1;
        }
    }

    private static int indexOf(String[] values, String value) {
        for (var i = 0; i < values.length; i++) {
            if (values[i].equals(value))
                return i;
        }
        return 0;
    }
}

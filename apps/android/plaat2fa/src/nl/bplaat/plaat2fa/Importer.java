/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;

import android.app.AlertDialog;
import android.net.Uri;
import android.view.View;
import androidx.activity.ComponentActivity;

import nl.bplaat.plaat2fa.models.Account;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONException;
import org.json.JSONObject;

/// Imports backups and otpauth links into the vault after the user confirmed it
public final class Importer {
    // Biggest backup file that is read
    private static final int MAX_FILE_SIZE = 32 * 1024 * 1024;

    private Importer() {}

    public static void importFile(ComponentActivity activity, View anchor, Uri uri) {
        try (var input = activity.getContentResolver().openInputStream(uri)) {
            if (input == null)
                throw new IOException("Can't open " + uri);
            var output = new ByteArrayOutputStream();
            var buffer = new byte[8192];
            int read;
            while ((read = input.read(buffer)) != -1) {
                output.write(buffer, 0, read);
                if (output.size() > MAX_FILE_SIZE)
                    throw new IOException("File too big");
            }
            importContent(activity, anchor, new String(output.toByteArray(), StandardCharsets.UTF_8));
        } catch (IOException exception) {
            showMessage(anchor, activity.getString(R.string.import_error_message, exception.getMessage()));
        }
    }

    /// Import the accounts of a backup or otpauth links, a single new account is added without asking
    public static void importContent(ComponentActivity activity, View anchor, String content) {
        String format;
        var accounts = new ArrayList<Account>();
        try {
            var json = new JSONObject(Native.parseImport(content));
            format = json.getString("format");
            var jsonAccounts = json.getJSONArray("accounts");
            for (var i = 0; i < jsonAccounts.length(); i++)
                accounts.add(Account.fromJSON(jsonAccounts.getJSONObject(i)));
        } catch (RuntimeException | JSONException exception) {
            showMessage(anchor, activity.getString(R.string.import_error_message, exception.getMessage()));
            return;
        }

        // Accounts with the secret of an existing account are duplicates
        var vault = Vault.get(activity);
        var secrets = new HashSet<String>();
        var newAccounts = new ArrayList<Account>();
        for (var account : accounts) {
            if (!vault.hasSecret(account.secret) && secrets.add(account.secret))
                newAccounts.add(account);
        }
        if (newAccounts.isEmpty()) {
            showMessage(anchor, activity.getString(R.string.import_nothing_message));
            return;
        }
        if (accounts.size() == 1) {
            vault.addAccounts(newAccounts);
            Sync.run(activity, null);
            showMessage(anchor, activity.getString(R.string.import_added_message, newAccounts.get(0).service));
            return;
        }

        var duplicates = accounts.size() - newAccounts.size();
        new AlertDialog.Builder(activity)
            .setTitle(
                activity.getString(R.string.import_alert_title_label, newAccounts.size(), formatName(activity, format)))
            .setMessage(duplicates > 0 ? activity.getString(R.string.import_alert_duplicates_label, duplicates) : null)
            .setPositiveButton(R.string.import_alert_import_button,
                (dialog, which) -> {
                    vault.addAccounts(newAccounts);
                    Sync.run(activity, null);
                    showMessage(anchor, activity.getString(R.string.import_done_message, newAccounts.size()));
                })
            .setNegativeButton(R.string.import_alert_cancel_button, null)
            .show();
    }

    private static String formatName(ComponentActivity activity, String format) {
        return activity.getString(switch (format) {
            case "twofauth" -> R.string.import_format_twofauth;
            case "google_authenticator" -> R.string.import_format_google_authenticator;
            default -> R.string.import_format_otpauth;
        });
    }

    private static void showMessage(View anchor, String message) {
        // The add button only exists in the main activity
        Snackbar.make(anchor, message, Snackbar.LENGTH_LONG)
            .setAnchorView(anchor.getRootView().findViewById(R.id.main_add_button))
            .show();
    }
}

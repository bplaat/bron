/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;

import android.app.AlertDialog;
import android.app.NotificationManager;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.OpenableColumns;
import android.text.format.DateUtils;
import android.text.format.Formatter;
import android.util.Patterns;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.bplaat.plaatnotes.Api;
import nl.bplaat.plaatnotes.DropUpload;
import nl.bplaat.plaatnotes.Push;
import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.models.Device;
import nl.bplaat.plaatnotes.models.FileDrop;
import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.android.fetch.FetchFileTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

// Send files and texts to the other devices of the user or to another user, like AirDrop through the server
public class DropActivity extends BaseActivity {
    private static final int REFRESH_INTERVAL = 15 * 1000;
    // The target of all devices of the user, the other targets are device ids
    private static final String TARGET_ALL = "all";
    private static final String TARGET_OTHER = "other";

    private record PickedFile(Uri uri, String name, String mimeType, long size) {}

    private static @Nullable Runnable onChanged;

    private final List<PickedFile> files = new ArrayList<>();
    private List<Device> devices = new ArrayList<>();
    private String target = TARGET_ALL;
    private boolean sending = false;
    private @Nullable FileDrop savingDrop;

    private final ActivityResultLauncher<String[]> attachLauncher =
        registerForActivityResult(new ActivityResultContracts.OpenMultipleDocuments(), uris -> {
            for (var uri : uris)
                addFile(uri);
            updateFiles();
        });
    private final ActivityResultLauncher<Intent> saveLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
            var data = result.getData();
            var uri = data != null ? data.getData() : null;
            var drop = savingDrop;
            savingDrop = null;
            if (result.getResultCode() == RESULT_OK && uri != null && drop != null)
                download(drop, uri);
        });
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable refresh = new Runnable() {
        @Override
        public void run() {
            load();
            handler.postDelayed(this, REFRESH_INTERVAL);
        }
    };

    private @SuppressWarnings({"null", "NullAway.Init"}) SwipeRefreshLayout swipeRefresh;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout filesList;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText textInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout targetsList;
    private @SuppressWarnings({"null", "NullAway.Init"}) View emailLayout;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText emailInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ProgressBar progressBar;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button attachButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button sendButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout receivedList;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout sentList;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout devicesList;

    // A push notification of a new drop refreshes the open page
    public static void notifyChanged() {
        if (onChanged != null)
            new Handler(Looper.getMainLooper()).post(onChanged);
    }

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_drop);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.drop_scroll));

        findViewById(R.id.drop_back_button).setOnClickListener(view -> finish());
        swipeRefresh = findViewById(R.id.drop_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnRefreshListener(this::load);
        filesList = findViewById(R.id.drop_files);
        textInput = findViewById(R.id.drop_text_input);
        targetsList = findViewById(R.id.drop_targets);
        emailLayout = findViewById(R.id.drop_email_layout);
        emailInput = findViewById(R.id.drop_email_input);
        progressBar = findViewById(R.id.drop_progress);
        attachButton = findViewById(R.id.drop_attach_button);
        sendButton = findViewById(R.id.drop_send_button);
        receivedList = findViewById(R.id.drop_received_list);
        sentList = findViewById(R.id.drop_sent_list);
        devicesList = findViewById(R.id.drop_devices_list);

        attachButton.setOnClickListener(view -> attachLauncher.launch(new String[] {"*/*"}));
        sendButton.setOnClickListener(view -> send());
        readSharedIntent(getIntent());
        updateFiles();
        updateTargets();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        readSharedIntent(intent);
        updateFiles();
    }

    @Override
    protected void onResume() {
        super.onResume();
        // Drop sends with the server, so it needs a login
        if (!api.isLoggedIn()) {
            openLogin();
            return;
        }
        onChanged = this::load;
        getSystemService(NotificationManager.class).cancelAll();
        Push.register(this);
        handler.post(refresh);
    }

    @Override
    protected void onPause() {
        super.onPause();
        onChanged = null;
        handler.removeCallbacks(refresh);
    }

    // Files and texts shared with the app from other apps
    @SuppressWarnings("deprecation")
    private void readSharedIntent(Intent intent) {
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            Uri stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream != null) {
                addFile(stream);
            } else {
                var text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
                if (text != null)
                    textInput.setText(text);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction())) {
            ArrayList<Uri> streams = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (streams != null) {
                for (var stream : streams)
                    addFile(stream);
            }
        }
        intent.setAction(null);
    }

    private void addFile(Uri uri) {
        var name = uri.getLastPathSegment();
        var size = -1L;
        try (var cursor = getContentResolver().query(uri, null, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                var nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                var sizeIndex = cursor.getColumnIndex(OpenableColumns.SIZE);
                if (nameIndex != -1 && !cursor.isNull(nameIndex))
                    name = cursor.getString(nameIndex);
                if (sizeIndex != -1 && !cursor.isNull(sizeIndex))
                    size = cursor.getLong(sizeIndex);
            }
        } catch (RuntimeException exception) {
            // Some apps share files without metadata
        }
        var mimeType = getContentResolver().getType(uri);
        files.add(new PickedFile(
            uri, name != null ? name : "file", mimeType != null ? mimeType : "application/octet-stream", size));
    }

    private void updateFiles() {
        filesList.removeAllViews();
        for (var file : files) {
            var item = inflateItem(filesList, R.drawable.ic_file, file.name(),
                file.size() >= 0 ? Formatter.formatShortFileSize(this, file.size()) : "");
            item.findViewById(R.id.drop_delete_button).setContentDescription(getString(R.string.drop_remove_button));
            item.findViewById(R.id.drop_delete_button).setOnClickListener(view -> {
                files.remove(file);
                updateFiles();
            });
            filesList.addView(item);
        }
    }

    private void updateTargets() {
        targetsList.removeAllViews();
        addTargetChip(getString(R.string.drop_target_all), TARGET_ALL);
        for (var device : devices) {
            if (!device.id.equals(settings.getDeviceId()))
                addTargetChip(device.name, device.id);
        }
        addTargetChip(getString(R.string.drop_target_other), TARGET_OTHER);
        emailLayout.setVisibility(target.equals(TARGET_OTHER) ? View.VISIBLE : View.GONE);
    }

    private void addTargetChip(String name, String id) {
        var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, targetsList, false);
        chip.setText(name);
        // A selected filter chip shows a check mark with less padding before it
        if (id.equals(target)) {
            chip.setSelected(true);
            chip.setCompoundDrawablesRelativeWithIntrinsicBounds(R.drawable.ic_chip_check, 0, 0, 0);
            chip.setPaddingRelative(dp(this, 8), 0, chip.getPaddingEnd(), 0);
        }
        chip.setOnClickListener(view -> {
            target = id;
            updateTargets();
            if (id.equals(TARGET_OTHER))
                emailInput.requestFocus();
        });
        targetsList.addView(chip);
    }

    // MARK: Load
    private void load() {
        var userId = api.getUserId();
        api.request("users/" + userId + "/devices")
            .then(
                data
                -> {
                    devices = parseList(data, Device::fromJSON);
                    // A removed device can't be a target anymore
                    if (!target.equals(TARGET_ALL) && !target.equals(TARGET_OTHER)
                        && devices.stream().noneMatch(device -> device.id.equals(target)))
                        target = TARGET_ALL;
                    updateTargets();
                    updateDevices();
                },
                this::onLoadError)
            .fetch();
        api.request("users/" + userId + "/drops")
            .then(
                data
                -> {
                    swipeRefresh.setRefreshing(false);
                    updateDrops(receivedList, parseList(data, FileDrop::fromJSON), true);
                },
                this::onLoadError)
            .fetch();
        api.request("users/" + userId + "/drops/sent")
            .then(data -> updateDrops(sentList, parseList(data, FileDrop::fromJSON), false), this::onLoadError)
            .fetch();
    }

    private void onLoadError(Exception exception) {
        swipeRefresh.setRefreshing(false);
        showError(swipeRefresh, exception, R.string.drop_load_error_message);
    }

    private interface Parser<T> {
        T parse(JSONObject json) throws JSONException;
    }

    private <T> List<T> parseList(byte[] data, Parser<T> parser) {
        var list = new ArrayList<T>();
        try {
            var array = Api.parse(data).getJSONArray("data");
            for (var i = 0; i < array.length(); i++)
                list.add(parser.parse(array.getJSONObject(i)));
        } catch (JSONException exception) {
            showError(swipeRefresh, exception, R.string.drop_load_error_message);
        }
        return list;
    }

    private View inflateItem(LinearLayout list, int iconId, String name, String details) {
        var item = LayoutInflater.from(this).inflate(R.layout.item_drop, list, false);
        ((ImageView)item.findViewById(R.id.drop_icon)).setImageResource(iconId);
        ((TextView)item.findViewById(R.id.drop_name_label)).setText(name);
        var detailsLabel = (TextView)item.findViewById(R.id.drop_details_label);
        detailsLabel.setText(details);
        detailsLabel.setVisibility(details.isEmpty() ? View.GONE : View.VISIBLE);
        return item;
    }

    private void addEmptyLabel(LinearLayout list, int textId) {
        var label = (TextView)LayoutInflater.from(this).inflate(R.layout.item_drop_empty, list, false);
        label.setText(textId);
        list.addView(label);
    }

    private void updateDrops(LinearLayout list, List<FileDrop> drops, boolean received) {
        list.removeAllViews();
        if (drops.isEmpty())
            addEmptyLabel(list, received ? R.string.drop_received_empty_label : R.string.drop_sent_empty_label);
        for (var drop : drops) {
            var details = new ArrayList<String>();
            details.add(received ? getString(R.string.drop_from_label, getSender(drop))
                                 : getString(R.string.drop_to_target_label, getRecipient(drop)));
            if (drop.text == null)
                details.add(Formatter.formatShortFileSize(this, drop.size));
            details.add(DateUtils
                    .getRelativeTimeSpanString(
                        Instant.parse(drop.createdAt).toEpochMilli(), System.currentTimeMillis(), 0)
                    .toString());
            var item = inflateItem(list, drop.text != null ? R.drawable.ic_content_copy : R.drawable.ic_file,
                drop.text != null ? drop.text : drop.name, String.join(" \u00b7 ", details));

            // A file is saved, a text copied and a link opened
            var actionButton = (ImageButton)item.findViewById(R.id.drop_action_button);
            var text = drop.text;
            if (text == null) {
                item.setOnClickListener(view -> save(drop));
                actionButton.setImageResource(R.drawable.ic_download);
                actionButton.setContentDescription(getString(R.string.drop_save_button));
                actionButton.setOnClickListener(view -> save(drop));
                actionButton.setVisibility(View.VISIBLE);
            } else {
                item.setOnClickListener(view -> copy(text));
                if (Patterns.WEB_URL.matcher(text.trim()).matches()) {
                    actionButton.setImageResource(R.drawable.ic_open_in_new);
                    actionButton.setContentDescription(getString(R.string.drop_open_button));
                    actionButton.setOnClickListener(view -> open(Uri.parse(text.trim()), null));
                    actionButton.setVisibility(View.VISIBLE);
                }
            }
            item.findViewById(R.id.drop_delete_button)
                .setOnClickListener(view
                    -> api.request("DELETE", "drops/" + drop.id, null)
                        .then(data
                            -> load(),
                            exception -> showError(swipeRefresh, exception, R.string.drop_delete_error_message))
                        .fetch());
            list.addView(item);
        }
    }

    private String getSender(FileDrop drop) {
        if (!drop.senderId.equals(api.getUserId()))
            return drop.senderName;
        return drop.senderDeviceName != null ? drop.senderDeviceName : getString(R.string.drop_unknown_device);
    }

    private String getRecipient(FileDrop drop) {
        if (!drop.recipientId.equals(api.getUserId()))
            return drop.recipientName;
        return drop.recipientDeviceName != null ? drop.recipientDeviceName : getString(R.string.drop_target_all);
    }

    private void updateDevices() {
        devicesList.removeAllViews();
        for (var device : devices) {
            var isThis = device.id.equals(settings.getDeviceId());
            var details = new ArrayList<String>();
            if (isThis)
                details.add(getString(R.string.drop_this_device_label));
            details.add(getString(device.hasPush ? R.string.drop_push_on_label : R.string.drop_push_off_label));
            var item = inflateItem(devicesList,
                device.platform.equals("android") ? R.drawable.ic_cellphone : R.drawable.ic_monitor, device.name,
                String.join(" \u00b7 ", details));
            var deleteButton = (ImageButton)item.findViewById(R.id.drop_delete_button);
            if (isThis) {
                item.setOnClickListener(view -> rename(device));
                deleteButton.setImageResource(R.drawable.ic_pencil);
                deleteButton.setContentDescription(getString(R.string.drop_rename_button));
                deleteButton.setOnClickListener(view -> rename(device));
            } else {
                deleteButton.setContentDescription(getString(R.string.drop_remove_device_button));
                deleteButton.setOnClickListener(view
                    -> new AlertDialog.Builder(this)
                        .setTitle(R.string.drop_remove_device_button)
                        .setMessage(getString(R.string.drop_remove_device_alert_message_label, device.name))
                        .setPositiveButton(R.string.drop_remove_device_button,
                            (dialog, which)
                                -> api.request("DELETE", "devices/" + device.id, null)
                                    .then(data
                                        -> load(),
                                        exception
                                        -> showError(swipeRefresh, exception, R.string.drop_delete_error_message))
                                    .fetch())
                        .setNegativeButton(R.string.cancel_button, null)
                        .show());
            }
            devicesList.addView(item);
        }
    }

    // The name other devices see for this one
    private void rename(Device device) {
        var input = (EditText)LayoutInflater.from(this).inflate(R.layout.dialog_input, null, false);
        input.setText(device.name);
        var container = new LinearLayout(this);
        container.setPadding(dp(this, 24), dp(this, 8), dp(this, 24), 0);
        container.addView(input,
            new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        new AlertDialog.Builder(this)
            .setTitle(R.string.drop_rename_button)
            .setView(container)
            .setPositiveButton(R.string.save_button,
                (dialog, which) -> {
                    var name = input.getText().toString().trim();
                    if (name.isEmpty())
                        return;
                    settings.setDeviceName(name);
                    Push.register(this);
                    handler.postDelayed(this::load, 500);
                })
            .setNegativeButton(R.string.cancel_button, null)
            .show();
    }

    // MARK: Send
    private void send() {
        if (sending)
            return;
        var text = textInput.getText().toString();
        if (files.isEmpty() && text.isBlank()) {
            Snackbar.make(swipeRefresh, R.string.drop_nothing_message, Snackbar.LENGTH_SHORT).show();
            return;
        }
        var email = emailInput.getText().toString().trim();
        if (target.equals(TARGET_OTHER) && email.isEmpty()) {
            emailInput.requestFocus();
            return;
        }
        setSending(true);
        sendNext(new ArrayList<>(files), text, email);
    }

    private void setSending(boolean sending) {
        this.sending = sending;
        sendButton.setEnabled(!sending);
        attachButton.setEnabled(!sending);
        progressBar.setVisibility(sending ? View.VISIBLE : View.GONE);
        progressBar.setIndeterminate(true);
    }

    // Send the files one by one and the text last
    private void sendNext(List<PickedFile> queue, String text, String email) {
        if (!queue.isEmpty()) {
            var file = queue.remove(0);
            var uri = Uri.parse(api.url("users/" + api.getUserId() + "/drops"))
                          .buildUpon()
                          .appendQueryParameter("name", file.name());
            appendTarget(uri, email);
            DropUpload.upload(this, uri.build().toString(), api.getAuthorization(), file.uri(), file.mimeType(),
                file.size(),
                (sent, total)
                    -> {
                    progressBar.setIndeterminate(false);
                    progressBar.setProgress((int)(sent * 1000 / Math.max(total, 1)));
                },
                ()
                    -> {
                    files.remove(file);
                    updateFiles();
                    progressBar.setIndeterminate(true);
                    sendNext(queue, text, email);
                },
                this::onSendError);
            return;
        }
        if (text.isBlank()) {
            onSent();
            return;
        }
        try {
            var body = new JSONObject().put("text", text);
            if (target.equals(TARGET_OTHER)) {
                body.put("recipientEmail", email);
            } else if (!target.equals(TARGET_ALL)) {
                body.put("recipientDeviceId", target);
            }
            var deviceId = settings.getDeviceId();
            if (deviceId != null)
                body.put("senderDeviceId", deviceId);
            api.request("POST", "users/" + api.getUserId() + "/drops/text", body)
                .then(
                    data
                    -> {
                        textInput.setText("");
                        onSent();
                    },
                    this::onSendError)
                .fetch();
        } catch (JSONException exception) {
            onSendError(exception);
        }
    }

    private void appendTarget(Uri.Builder uri, String email) {
        if (target.equals(TARGET_OTHER)) {
            uri.appendQueryParameter("recipientEmail", email);
        } else if (!target.equals(TARGET_ALL)) {
            uri.appendQueryParameter("recipientDeviceId", target);
        }
        var deviceId = settings.getDeviceId();
        if (deviceId != null)
            uri.appendQueryParameter("senderDeviceId", deviceId);
    }

    private void onSent() {
        setSending(false);
        Snackbar.make(swipeRefresh, R.string.drop_sent_message, Snackbar.LENGTH_SHORT).show();
        load();
    }

    private void onSendError(Exception exception) {
        setSending(false);
        var status = Api.getStatus(exception);
        // An unknown email or device is a validation error of that field
        if (status == 400 && exception instanceof FetchException fetchException
            && new String(fetchException.getBody(), StandardCharsets.UTF_8).contains("not_found")) {
            Snackbar.make(swipeRefresh, R.string.drop_no_recipient_message, Snackbar.LENGTH_LONG).show();
        } else if (status == 413) {
            Snackbar.make(swipeRefresh, R.string.drop_too_large_message, Snackbar.LENGTH_LONG).show();
        } else {
            showError(swipeRefresh, exception, R.string.drop_send_error_message);
        }
    }

    // MARK: Received
    private void save(FileDrop drop) {
        savingDrop = drop;
        try {
            saveLauncher.launch(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(drop.mimeType)
                    .putExtra(Intent.EXTRA_TITLE, drop.name));
        } catch (ActivityNotFoundException exception) {
            savingDrop = null;
            Snackbar.make(swipeRefresh, R.string.drop_save_error_message, Snackbar.LENGTH_LONG).show();
        }
    }

    private void download(FileDrop drop, Uri uri) {
        progressBar.setVisibility(View.VISIBLE);
        progressBar.setIndeterminate(false);
        FetchFileTask.with(this)
            .load(api.url("drops/" + drop.id + "/file"))
            .header("Authorization", api.getAuthorization())
            .into(
                isAppended
                -> {
                    var output = getContentResolver().openOutputStream(uri, isAppended ? "wa" : "wt");
                    if (output == null)
                        throw new IOException("Can't open " + uri);
                    return output;
                },
                0)
            .progress((downloaded, total) -> {
                progressBar.setIndeterminate(total <= 0);
                if (total > 0)
                    progressBar.setProgress((int)(downloaded * 1000 / total));
            })
            .then(
                ()
                    -> {
                    progressBar.setVisibility(View.GONE);
                    Snackbar.make(swipeRefresh, R.string.drop_saved_message, Snackbar.LENGTH_LONG)
                        .setAction(R.string.drop_open_button, view -> open(uri, drop.mimeType))
                        .show();
                },
                exception -> {
                    progressBar.setVisibility(View.GONE);
                    showError(swipeRefresh, exception, R.string.drop_save_error_message);
                })
            .fetch();
    }

    private void copy(String text) {
        getSystemService(ClipboardManager.class)
            .setPrimaryClip(ClipData.newPlainText(getString(R.string.drop_title_label), text));
        // Android 13 and higher show their own copied message
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU)
            Snackbar.make(swipeRefresh, R.string.drop_copied_message, Snackbar.LENGTH_SHORT).show();
    }

    private void open(Uri uri, @Nullable String mimeType) {
        var intent = new Intent(Intent.ACTION_VIEW).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        if (mimeType != null) {
            intent.setDataAndType(uri, mimeType);
        } else {
            intent.setData(uri);
        }
        try {
            startActivity(intent);
        } catch (ActivityNotFoundException exception) {
            Snackbar.make(swipeRefresh, R.string.drop_open_error_message, Snackbar.LENGTH_LONG).show();
        }
    }
}

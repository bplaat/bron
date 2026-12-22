/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.activities;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.util.Base64;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.Log;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.TextView;

import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.plaat2fa.R;
import nl.plaatsoft.plaat2fa.Sync;
import nl.plaatsoft.plaat2fa.Vault;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class LoginActivity extends BaseActivity {
    // The callback page of the server opens this link to hand an OIDC login over to the app
    private static final String OIDC_REDIRECT_HOST = "oidc";
    // Wait until the server URL is typed before loading its login methods
    private static final long CONFIG_DELAY = 500;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable loadConfigRunnable = this::loadConfig;
    private @Nullable FetchDataTask configTask;

    private @SuppressWarnings({"null", "NullAway.Init"}) EditText serverInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText emailInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText passwordInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView errorLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button submitButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button oidcButton;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_login);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.login_scroll));

        findViewById(R.id.login_back_button).setOnClickListener(view -> finish());
        serverInput = findViewById(R.id.login_server_input);
        emailInput = findViewById(R.id.login_email_input);
        passwordInput = findViewById(R.id.login_password_input);
        errorLabel = findViewById(R.id.login_error_label);
        submitButton = findViewById(R.id.login_submit_button);
        oidcButton = findViewById(R.id.login_oidc_button);

        serverInput.setText(settings.getServerUrl());
        serverInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                handler.removeCallbacks(loadConfigRunnable);
                handler.postDelayed(loadConfigRunnable, CONFIG_DELAY);
            }
        });
        passwordInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId != EditorInfo.IME_ACTION_DONE)
                return false;
            login();
            return true;
        });
        submitButton.setOnClickListener(view -> login());
        oidcButton.setOnClickListener(view -> loginWithOidc());
        loadConfig();
        collectOidcLogin(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        collectOidcLogin(intent);
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        handler.removeCallbacks(loadConfigRunnable);
        if (configTask != null)
            configTask.cancel();
    }

    private String getServerUrl() {
        var serverUrl = serverInput.getText().toString().trim().replaceAll("/+$", "");
        if (!serverUrl.startsWith("http://") && !serverUrl.startsWith("https://"))
            serverUrl = "https://" + serverUrl;
        return serverUrl;
    }

    // Show the login methods that the server has enabled
    private void loadConfig() {
        if (configTask != null)
            configTask.cancel();
        if (serverInput.getText().toString().trim().isEmpty()) {
            showLoginMethods(true, null);
            return;
        }
        configTask = FetchDataTask.with(this)
                         .load(getServerUrl() + "/api/auth/config")
                         .then(
                             data
                             -> {
                                 try {
                                     var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
                                     showLoginMethods(json.getBoolean("passwordEnabled"),
                                         json.isNull("oidcName") ? null : json.getString("oidcName"));
                                 } catch (JSONException exception) {
                                     showLoginMethods(true, null);
                                 }
                             },
                             exception -> showLoginMethods(true, null))
                         .fetch();
    }

    private void showLoginMethods(boolean passwordEnabled, @Nullable String oidcName) {
        var passwordVisibility = passwordEnabled ? View.VISIBLE : View.GONE;
        findViewById(R.id.login_email_layout).setVisibility(passwordVisibility);
        findViewById(R.id.login_password_layout).setVisibility(passwordVisibility);
        submitButton.setVisibility(passwordVisibility);
        findViewById(R.id.login_or_label).setVisibility(passwordEnabled && oidcName != null ? View.VISIBLE : View.GONE);
        oidcButton.setVisibility(oidcName != null ? View.VISIBLE : View.GONE);
        if (oidcName != null)
            oidcButton.setText(getString(R.string.login_oidc_button, oidcName));
    }

    private void login() {
        var serverUrl = getServerUrl();
        String body;
        try {
            body = new JSONObject()
                       .put("email", emailInput.getText().toString().trim())
                       .put("password", passwordInput.getText().toString())
                       .toString();
        } catch (JSONException exception) {
            return;
        }

        submitButton.setEnabled(false);
        errorLabel.setVisibility(View.GONE);
        FetchDataTask.with(this)
            .load(serverUrl + "/api/auth/login")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(body)
            .then(
                data
                -> {
                    submitButton.setEnabled(true);
                    connect(serverUrl, data);
                },
                exception -> {
                    submitButton.setEnabled(true);
                    if (exception instanceof FetchException fetchException
                        && (fetchException.getStatus() == 400 || fetchException.getStatus() == 401)) {
                        showError(R.string.login_error_invalid);
                        return;
                    }
                    Log.e(getPackageName(), "Can't login", exception);
                    showError(R.string.login_error_server);
                })
            .fetch();
    }

    // Log in in the browser, the server hands the login over with a code that only this verifier collects
    private void loginWithOidc() {
        var serverUrl = getServerUrl();
        var encoder = Base64.getUrlEncoder().withoutPadding();
        var verifierBytes = new byte[32];
        new SecureRandom().nextBytes(verifierBytes);
        var verifier = encoder.encodeToString(verifierBytes);
        String challenge;
        try {
            challenge = encoder.encodeToString(
                MessageDigest.getInstance("SHA-256").digest(verifier.getBytes(StandardCharsets.US_ASCII)));
        } catch (NoSuchAlgorithmException exception) {
            throw new IllegalStateException(exception);
        }
        settings.setServerUrl(serverUrl);
        settings.setOidcVerifier(verifier);

        // A browser that supports Custom Tabs opens the login on top of the app
        var intent =
            new Intent(Intent.ACTION_VIEW, Uri.parse(serverUrl + "/api/auth/oidc/authorize?appChallenge=" + challenge));
        var extras = new Bundle();
        extras.putBinder("android.support.customtabs.extra.SESSION", null);
        intent.putExtras(extras);
        errorLabel.setVisibility(View.GONE);
        try {
            startActivity(intent);
        } catch (ActivityNotFoundException exception) {
            showError(R.string.login_error_browser);
        }
    }

    private void collectOidcLogin(Intent intent) {
        var uri = intent.getData();
        if (uri == null || !OIDC_REDIRECT_HOST.equals(uri.getHost()))
            return;
        // A login is collected once, and only when this app started it
        intent.setData(null);
        var code = uri.getQueryParameter("code");
        var verifier = settings.getOidcVerifier();
        settings.setOidcVerifier(null);
        if (code == null || verifier == null)
            return;

        String body;
        try {
            body = new JSONObject().put("code", code).put("codeVerifier", verifier).toString();
        } catch (JSONException exception) {
            return;
        }
        var serverUrl = settings.getServerUrl();
        oidcButton.setEnabled(false);
        errorLabel.setVisibility(View.GONE);
        FetchDataTask.with(this)
            .load(serverUrl + "/api/auth/oidc/app-login")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(body)
            .then(
                data
                -> {
                    oidcButton.setEnabled(true);
                    connect(serverUrl, data);
                },
                exception -> {
                    oidcButton.setEnabled(true);
                    Log.e(getPackageName(), "Can't collect OIDC login", exception);
                    showError(R.string.login_error_oidc);
                })
            .fetch();
    }

    private void connect(String serverUrl, byte[] data) {
        try {
            var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
            settings.setServerUrl(serverUrl);
            Vault.get(this).connect(serverUrl, json.getString("token"), json.getString("userId"));
            Sync.run(this, null);
            finish();
        } catch (JSONException exception) {
            Log.e(getPackageName(), "Can't parse login response", exception);
            showError(R.string.login_error_server);
        }
    }

    private void showError(int textId) {
        errorLabel.setText(textId);
        errorLabel.setVisibility(View.VISIBLE);
    }
}

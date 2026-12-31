/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.activities;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.util.Base64;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.TextView;
import androidx.activity.OnBackPressedCallback;

import nl.bplaat.plaatnotes.R;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class LoginActivity extends BaseActivity {
    // The intent to open after the login, like a file that was shared with the app
    public static final String EXTRA_NEXT = "next";

    // The callback page of the server opens this link to hand an OIDC login over to the app
    private static final String OIDC_REDIRECT_HOST = "oidc";

    private @Nullable FetchDataTask configTask;
    // The server of the methods page
    private String serverUrl = "";
    private final OnBackPressedCallback methodsPageCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            showServerPage();
        }
    };

    private @SuppressWarnings({"null", "NullAway.Init"}) TextView taglineLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) View serverPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText serverInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView serverErrorLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button continueButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) View methodsPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText emailInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText passwordInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView errorLabel;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button submitButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button forgotPasswordButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button oidcButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) Button oidcTonalButton;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_login);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.login_scroll));

        getOnBackPressedDispatcher().addCallback(this, methodsPageCallback);
        findViewById(R.id.login_back_button).setOnClickListener(view -> getOnBackPressedDispatcher().onBackPressed());
        taglineLabel = findViewById(R.id.login_tagline_label);
        serverPage = findViewById(R.id.login_server_page);
        serverInput = findViewById(R.id.login_server_input);
        serverErrorLabel = findViewById(R.id.login_server_error_label);
        continueButton = findViewById(R.id.login_continue_button);
        methodsPage = findViewById(R.id.login_methods_page);
        emailInput = findViewById(R.id.login_email_input);
        passwordInput = findViewById(R.id.login_password_input);
        errorLabel = findViewById(R.id.login_error_label);
        submitButton = findViewById(R.id.login_submit_button);
        forgotPasswordButton = findViewById(R.id.login_forgot_password_button);
        oidcButton = findViewById(R.id.login_oidc_button);
        oidcTonalButton = findViewById(R.id.login_oidc_tonal_button);

        serverInput.setText(settings.getServerUrl());
        serverInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId != EditorInfo.IME_ACTION_GO)
                return false;
            loadLoginMethods();
            return true;
        });
        continueButton.setOnClickListener(view -> loadLoginMethods());
        passwordInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId != EditorInfo.IME_ACTION_DONE)
                return false;
            login();
            return true;
        });
        submitButton.setOnClickListener(view -> login());
        forgotPasswordButton.setOnClickListener(
            view -> openBrowser(new Intent(Intent.ACTION_VIEW, Uri.parse(serverUrl + "/auth/forgot-password"))));
        oidcButton.setOnClickListener(view -> loginWithOidc());
        oidcTonalButton.setOnClickListener(view -> loginWithOidc());
        showServerPage();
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
        if (configTask != null)
            configTask.cancel();
    }

    // Ask the server which login methods it has, then show them on the methods page
    private void loadLoginMethods() {
        var input = serverInput.getText().toString().trim().replaceAll("/+$", "");
        if (input.isEmpty())
            return;
        var url = input.startsWith("http://") || input.startsWith("https://") ? input : "https://" + input;

        if (configTask != null)
            configTask.cancel();
        continueButton.setEnabled(false);
        serverErrorLabel.setVisibility(View.GONE);
        configTask =
            FetchDataTask.with(this)
                .load(url + "/api/auth/config")
                .then(
                    data
                    -> {
                        continueButton.setEnabled(true);
                        try {
                            var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
                            serverUrl = url;
                            showMethodsPage(json.getBoolean("passwordEnabled"), json.optBoolean("passwordResetEnabled"),
                                json.isNull("oidcName") ? null : json.getString("oidcName"));
                        } catch (JSONException exception) {
                            Log.e(getPackageName(), "Can't parse login methods");
                            showError(R.string.login_error_server);
                        }
                    },
                    exception -> {
                        continueButton.setEnabled(true);
                        Log.e(getPackageName(), "Can't load login methods", exception);
                        showError(R.string.login_error_server);
                    })
                .fetch();
    }

    private void showServerPage() {
        methodsPageCallback.setEnabled(false);
        // The login is the first page of the app, so there is only a back button to the server page
        findViewById(R.id.login_back_button).setVisibility(View.INVISIBLE);
        taglineLabel.setText(R.string.login_tagline_label);
        methodsPage.setVisibility(View.GONE);
        serverPage.setVisibility(View.VISIBLE);
    }

    private void showMethodsPage(boolean passwordEnabled, boolean passwordResetEnabled, @Nullable String oidcName) {
        methodsPageCallback.setEnabled(true);
        findViewById(R.id.login_back_button).setVisibility(View.VISIBLE);
        taglineLabel.setText(getString(R.string.login_server_tagline_label, Uri.parse(serverUrl).getHost()));
        serverPage.setVisibility(View.GONE);
        methodsPage.setVisibility(View.VISIBLE);
        errorLabel.setVisibility(View.GONE);

        var passwordVisibility = passwordEnabled ? View.VISIBLE : View.GONE;
        findViewById(R.id.login_email_layout).setVisibility(passwordVisibility);
        findViewById(R.id.login_password_layout).setVisibility(passwordVisibility);
        submitButton.setVisibility(passwordVisibility);
        forgotPasswordButton.setVisibility(passwordEnabled && passwordResetEnabled ? View.VISIBLE : View.GONE);
        findViewById(R.id.login_or_label).setVisibility(passwordEnabled && oidcName != null ? View.VISIBLE : View.GONE);
        oidcButton.setVisibility(oidcName != null && !passwordEnabled ? View.VISIBLE : View.GONE);
        oidcTonalButton.setVisibility(oidcName != null && passwordEnabled ? View.VISIBLE : View.GONE);
        if (oidcName != null) {
            var text = getString(R.string.login_oidc_button, oidcName);
            oidcButton.setText(text);
            oidcTonalButton.setText(text);
        }
    }

    private void login() {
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
            .header("Accept-Language", getLanguageTag())
            .body(body)
            .then(
                data
                -> {
                    submitButton.setEnabled(true);
                    connect(serverUrl, data);
                },
                exception -> {
                    submitButton.setEnabled(true);
                    if (exception instanceof FetchException fetchException) {
                        var status = fetchException.getStatus();
                        if (status == 400 || status == 401) {
                            showError(R.string.login_error_invalid);
                            return;
                        }
                        if (status == 429) {
                            showError(R.string.login_error_rate_limited);
                            return;
                        }
                    }
                    Log.e(getPackageName(), "Can't login", exception);
                    showError(R.string.login_error_server);
                })
            .fetch();
    }

    // Log in in the browser, the server hands the login over with a code that only this verifier collects
    private void loginWithOidc() {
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
        openBrowser(intent);
    }

    private void openBrowser(Intent intent) {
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
        var oidcServerUrl = settings.getServerUrl();
        setOidcEnabled(false);
        errorLabel.setVisibility(View.GONE);
        FetchDataTask.with(this)
            .load(oidcServerUrl + "/api/auth/oidc/app-login")
            .method("POST")
            .header("Content-Type", "application/json")
            .header("Accept-Language", getLanguageTag())
            .body(body)
            .then(
                data
                -> {
                    setOidcEnabled(true);
                    connect(oidcServerUrl, data);
                },
                exception -> {
                    setOidcEnabled(true);
                    Log.e(getPackageName(), "Can't collect OIDC login", exception);
                    showError(R.string.login_error_oidc);
                })
            .fetch();
    }

    private void setOidcEnabled(boolean enabled) {
        oidcButton.setEnabled(enabled);
        oidcTonalButton.setEnabled(enabled);
    }

    // The server mails users without a chosen language in the language of the app
    private String getLanguageTag() {
        return getResources().getConfiguration().getLocales().get(0).toLanguageTag();
    }

    @SuppressWarnings("deprecation")
    private void connect(String serverUrl, byte[] data) {
        try {
            var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
            api.login(serverUrl, json.getString("token"), json.getString("userId"));
            Intent next = getIntent().getParcelableExtra(EXTRA_NEXT);
            startActivity(next != null && next.getComponent() != null ? next : new Intent(this, MainActivity.class));
            finish();
        } catch (JSONException exception) {
            // JSON errors contain the parsed text, which can hold secrets, so they are logged without it
            Log.e(getPackageName(), "Can't parse login response");
            showError(R.string.login_error_server);
        }
    }

    // Show the error on the page that is open
    private void showError(int textId) {
        var label = methodsPage.getVisibility() == View.VISIBLE ? errorLabel : serverErrorLabel;
        label.setText(textId);
        label.setVisibility(View.VISIBLE);
    }
}

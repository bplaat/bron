/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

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

import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Sync;
import nl.bplaat.plaat2fa.Vault;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchException;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class LoginActivity extends BaseActivity {
    // The callback page of the server opens this link to hand an OIDC login over to the app
    private static final String OIDC_REDIRECT_HOST = "oidc";

    private final Signal<@Nullable Methods> methods = signal(null);
    private final Signal<Boolean> busy = signal(false);
    private final Signal<@Nullable Integer> error = signal(null);
    private @Nullable FetchDataTask configTask;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText serverInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText emailInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText passwordInput;

    /// The login methods of a server, the methods page shows them
    private record Methods(String serverUrl, boolean password, boolean passwordReset, @Nullable String oidcName) {}

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_login);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), findViewById(R.id.login_scroll));
        serverInput = findViewById(R.id.login_server_input);
        emailInput = findViewById(R.id.login_email_input);
        passwordInput = findViewById(R.id.login_password_input);
        Button continueButton = findViewById(R.id.login_continue_button);
        Button submitButton = findViewById(R.id.login_submit_button);
        Button forgotPasswordButton = findViewById(R.id.login_forgot_password_button);
        Button oidcButton = findViewById(R.id.login_oidc_button);
        Button oidcTonalButton = findViewById(R.id.login_oidc_tonal_button);

        // Back goes from the methods page to the server page
        var methodsPageCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                batch(() -> {
                    methods.set(null);
                    error.set(null);
                });
            }
        };
        getOnBackPressedDispatcher().addCallback(this, methodsPageCallback);
        findViewById(R.id.login_back_button).setOnClickListener(view -> getOnBackPressedDispatcher().onBackPressed());

        // Server page
        serverInput.setText(settings.getServerUrl());
        serverInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId != EditorInfo.IME_ACTION_GO)
                return false;
            loadLoginMethods();
            return true;
        });
        continueButton.setOnClickListener(view -> loadLoginMethods());

        // Methods page
        passwordInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId != EditorInfo.IME_ACTION_DONE)
                return false;
            login();
            return true;
        });
        submitButton.setOnClickListener(view -> login());
        forgotPasswordButton.setOnClickListener(
            view -> openBrowser(new Intent(Intent.ACTION_VIEW, Uri.parse(serverUrl() + "/auth/forgot-password"))));
        oidcButton.setOnClickListener(view -> loginWithOidc());
        oidcTonalButton.setOnClickListener(view -> loginWithOidc());

        effect(() -> methodsPageCallback.setEnabled(methods.get() != null));
        text(findViewById(R.id.login_tagline_label), () -> {
            var current = methods.get();
            return current != null
                ? getString(R.string.login_server_tagline_label, Uri.parse(current.serverUrl()).getHost())
                : getString(R.string.login_tagline_label);
        });
        visible(findViewById(R.id.login_server_page), () -> methods.get() == null);
        visible(findViewById(R.id.login_methods_page), () -> methods.get() != null);
        bindError(findViewById(R.id.login_server_error_label), false);
        bindError(findViewById(R.id.login_error_label), true);
        var password = computed(() -> {
            var current = methods.get();
            return current != null && current.password();
        });
        var oidcName = computed(() -> {
            var current = methods.get();
            return current != null ? current.oidcName() : null;
        });
        for (var view :
            new View[] {findViewById(R.id.login_email_layout), findViewById(R.id.login_password_layout), submitButton})
            visible(view, password);
        visible(forgotPasswordButton, () -> {
            var current = methods.get();
            return current != null && current.password() && current.passwordReset();
        });
        visible(findViewById(R.id.login_or_label), () -> password.get() && oidcName.get() != null);
        visible(oidcButton, () -> oidcName.get() != null && !password.get());
        visible(oidcTonalButton, () -> oidcName.get() != null && password.get());
        for (var button : new Button[] {oidcButton, oidcTonalButton}) {
            text(button, () -> {
                var name = oidcName.get();
                return name != null ? getString(R.string.login_oidc_button, name) : null;
            });
        }
        for (var button : new Button[] {continueButton, submitButton, oidcButton, oidcTonalButton})
            bind(button, View::setEnabled, () -> !busy.get());

        collectOidcLogin(getIntent());
    }

    /// Shows the error on the page that is open
    private void bindError(TextView label, boolean methodsPage) {
        var shown = computed(() -> (methods.get() != null) == methodsPage ? error.get() : null);
        visible(label, () -> shown.get() != null);
        text(label, () -> {
            var textId = shown.get();
            return textId != null ? getText(textId) : null;
        });
    }

    private String serverUrl() {
        var current = methods.get();
        return current != null ? current.serverUrl() : "";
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
        startRequest();
        configTask = FetchDataTask.with(this)
                         .load(url + "/api/auth/config")
                         .then(
                             data
                             -> {
                                 busy.set(false);
                                 try {
                                     var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
                                     methods.set(new Methods(url, json.getBoolean("passwordEnabled"),
                                         json.optBoolean("passwordResetEnabled"),
                                         json.isNull("oidcName") ? null : json.getString("oidcName")));
                                 } catch (JSONException exception) {
                                     Log.e(getPackageName(), "Can't parse login methods");
                                     showError(R.string.login_error_server);
                                 }
                             },
                             exception -> {
                                 busy.set(false);
                                 Log.e(getPackageName(), "Can't load login methods", exception);
                                 showError(R.string.login_error_server);
                             })
                         .fetch();
    }

    /// Disables the buttons and hides the error until the request is done
    private void startRequest() {
        batch(() -> {
            busy.set(true);
            error.set(null);
        });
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

        var serverUrl = serverUrl();
        startRequest();
        FetchDataTask.with(this)
            .load(serverUrl + "/api/auth/login")
            .method("POST")
            .header("Content-Type", "application/json")
            .header("Accept-Language", getLanguageTag())
            .body(body)
            .then(
                data
                -> {
                    busy.set(false);
                    connect(serverUrl, data);
                },
                exception -> {
                    busy.set(false);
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
        var serverUrl = serverUrl();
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
        error.set(null);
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
        startRequest();
        FetchDataTask.with(this)
            .load(oidcServerUrl + "/api/auth/oidc/app-login")
            .method("POST")
            .header("Content-Type", "application/json")
            .header("Accept-Language", getLanguageTag())
            .body(body)
            .then(
                data
                -> {
                    busy.set(false);
                    connect(oidcServerUrl, data);
                },
                exception -> {
                    busy.set(false);
                    Log.e(getPackageName(), "Can't collect OIDC login", exception);
                    showError(R.string.login_error_oidc);
                })
            .fetch();
    }

    // The server mails users without a chosen language in the language of the app
    private String getLanguageTag() {
        return getResources().getConfiguration().getLocales().get(0).toLanguageTag();
    }

    private void connect(String serverUrl, byte[] data) {
        try {
            var json = new JSONObject(new String(data, StandardCharsets.UTF_8));
            settings.setServerUrl(serverUrl);
            Vault.get(this).connect(serverUrl, json.getString("token"), json.getString("userId"));
            Sync.run(this, null);
            finish();
        } catch (JSONException exception) {
            // JSON errors contain the parsed text, which can hold secrets, so they are logged without it
            Log.e(getPackageName(), "Can't parse login response");
            showError(R.string.login_error_server);
        }
    }

    private void showError(int textId) {
        error.set(textId);
    }
}

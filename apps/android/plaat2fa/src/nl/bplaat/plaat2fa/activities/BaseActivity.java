/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import java.util.Locale;

import android.app.KeyguardManager;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.PowerManager;
import android.os.SystemClock;
import android.view.View;
import android.view.WindowManager;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Settings;
import nl.plaatsoft.android.signals.Scope;

import org.jspecify.annotations.Nullable;

public abstract class BaseActivity extends ComponentActivity {
    // The app locks again when it was in the background for longer
    private static final long LOCK_TIMEOUT = 30 * 1000;
    private static boolean unlocked = false;
    private static int startedActivities = 0;
    private static long stoppedAt = 0;

    // The unlock prompt of this activity, so a recreated activity asks again instead of skipping the lock
    private boolean unlocking = false;
    private @Nullable CancellationSignal unlockSignal;

    /// Owns the effects of the activity, they stop when it is destroyed
    protected final Scope scope = new Scope();
    protected @SuppressWarnings({"null", "NullAway.Init"}) Settings settings;

    private final ActivityResultLauncher<Intent> unlockLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
            if (result.getResultCode() == RESULT_OK) {
                onUnlocked();
            } else {
                unlocking = false;
                finishAffinity();
            }
        });

    @Override
    protected void attachBaseContext(@SuppressWarnings("null") Context context) {
        super.attachBaseContext(context);
        settings = new Settings(context);

        // Only set the values that differ from the system configuration
        var configuration = new Configuration();
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            var language = settings.getLanguage();
            if (language == Settings.LANGUAGE_ENGLISH)
                configuration.setLocale(Locale.ENGLISH);
            if (language == Settings.LANGUAGE_DUTCH)
                configuration.setLocale(Locale.forLanguageTag("nl"));
        }

        // Android 9 and lower have no system dark mode, follow the battery saver instead
        var theme = settings.getTheme();
        if (theme == Settings.THEME_SYSTEM && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            theme = context.getSystemService(PowerManager.class).isPowerSaveMode() ? Settings.THEME_DARK
                                                                                   : Settings.THEME_LIGHT;
        }
        if (theme != Settings.THEME_SYSTEM) {
            configuration.uiMode =
                theme == Settings.THEME_DARK ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO;
        }
        applyOverrideConfiguration(configuration);
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        EdgeToEdge.enable(this);
        super.onCreate(savedInstanceState);
        // Keep the codes out of screenshots, screen recordings and the recent apps
        getWindow().setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE);
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        scope.dispose();
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (!settings.isAppLock()) {
            // Turning the app lock on must not lock the app that is open
            unlocked = true;
        } else if (startedActivities == 0 && SystemClock.elapsedRealtime() - stoppedAt > LOCK_TIMEOUT) {
            unlocked = false;
        }
        startedActivities++;
        if (!unlocked && !unlocking)
            unlock();
    }

    @Override
    protected void onStop() {
        super.onStop();
        if (--startedActivities == 0)
            stoppedAt = SystemClock.elapsedRealtime();

        // A prompt that is left behind is shown again when the activity returns
        if (unlockSignal != null) {
            unlockSignal.cancel();
            unlockSignal = null;
            unlocking = false;
        }
    }

    /// Whether the device has a screen lock that the app lock can use
    public static boolean canAppLock(Context context) {
        return context.getSystemService(KeyguardManager.class).isDeviceSecure();
    }

    // Hide the content until the user unlocked with a fingerprint, face or the screen lock
    private void unlock() {
        if (!canAppLock(this)) {
            unlocked = true;
            return;
        }
        unlocking = true;
        findViewById(android.R.id.content).setVisibility(View.INVISIBLE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            var signal = new CancellationSignal();
            unlockSignal = signal;
            new BiometricPrompt.Builder(this)
                .setTitle(getString(R.string.app_lock_title_label))
                .setAllowedAuthenticators(
                    BiometricManager.Authenticators.BIOMETRIC_WEAK | BiometricManager.Authenticators.DEVICE_CREDENTIAL)
                .build()
                .authenticate(signal, getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
                    @Override
                    public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
                        onUnlocked();
                    }

                    @Override
                    public void onAuthenticationError(int errorCode, CharSequence errorMessage) {
                        if (signal.isCanceled())
                            return;
                        unlockSignal = null;
                        unlocking = false;
                        // The system canceled the prompt, for example when the app went to the background
                        if (errorCode == BiometricPrompt.BIOMETRIC_ERROR_CANCELED)
                            return;
                        finishAffinity();
                    }
                });
        } else {
            @SuppressWarnings("deprecation")
            var intent = getSystemService(KeyguardManager.class)
                             .createConfirmDeviceCredentialIntent(getString(R.string.app_lock_title_label), null);
            unlockLauncher.launch(intent);
        }
    }

    private void onUnlocked() {
        unlocked = true;
        unlocking = false;
        unlockSignal = null;
        findViewById(android.R.id.content).setVisibility(View.VISIBLE);
    }
}

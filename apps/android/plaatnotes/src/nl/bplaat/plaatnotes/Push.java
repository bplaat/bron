/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes;

import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.os.Build;
import android.util.Log;

import com.google.android.gms.common.ConnectionResult;
import com.google.android.gms.common.GoogleApiAvailability;
import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.messaging.FirebaseMessaging;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

// This app is a device on the server that drops are sent to, with push notifications through Firebase Cloud
// Messaging when the .env file has a Firebase project. The deprecated token API is used, because the server sends to
// registration tokens with the FCM HTTP v1 API
@SuppressWarnings("deprecation")
public class Push {
    // The same channel as the server sends the drops in
    public static final String CHANNEL_ID = "drops";

    private static boolean registering = false;

    private Push() {}

    public static boolean isEnabled() {
        return !Config.FIREBASE_APP_ID.isEmpty();
    }

    public static void init(Context context) {
        if (!isEnabled())
            return;
        FirebaseApp.initializeApp(context,
            new FirebaseOptions.Builder()
                .setApplicationId(Config.FIREBASE_APP_ID)
                .setApiKey(Config.FIREBASE_API_KEY)
                .setProjectId(Config.FIREBASE_PROJECT_ID)
                .setGcmSenderId(Config.FIREBASE_SENDER_ID)
                .build());
        context.getSystemService(NotificationManager.class)
            .createNotificationChannel(new NotificationChannel(
                CHANNEL_ID, context.getString(R.string.push_channel_name), NotificationManager.IMPORTANCE_HIGH));
    }

    // Push notifications need Google Play services or microG, which presents itself as Google Play services
    public static boolean isAvailable(Context context) {
        return isEnabled()
            && GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(context) == ConnectionResult.SUCCESS;
    }

    // The device name the user chose for the phone, else its model
    public static String getDefaultDeviceName(Context context) {
        var name = android.provider.Settings.Global.getString(
            context.getContentResolver(), android.provider.Settings.Global.DEVICE_NAME);
        return name != null && !name.isEmpty() ? name : Build.MODEL;
    }

    public static String getDeviceName(Context context) {
        var name = new Settings(context).getDeviceName();
        return name != null ? name : getDefaultDeviceName(context);
    }

    // Create or update the device of this app with the push token, on every start, so a removed device comes back
    public static void register(Context context) {
        if (registering || !Api.get(context).isLoggedIn())
            return;
        registering = true;
        if (isAvailable(context)) {
            FirebaseMessaging.getInstance()
                .getToken()
                .addOnSuccessListener(token -> saveDevice(context, token))
                .addOnFailureListener(exception -> {
                    Log.e(context.getPackageName(), "Can't get push token", exception);
                    saveDevice(context, null);
                });
        } else {
            saveDevice(context, null);
        }
    }

    private static void saveDevice(Context context, @Nullable String token) {
        var api = Api.get(context);
        var settings = new Settings(context);
        var deviceId = settings.getDeviceId();
        JSONObject body;
        try {
            body = new JSONObject().put("name", getDeviceName(context));
            if (deviceId == null)
                body.put("platform", "android");
            if (token != null)
                body.put("pushToken", token);
        } catch (JSONException exception) {
            registering = false;
            return;
        }
        var userId = api.getUserId();
        (deviceId == null ? api.request("POST", "users/" + userId + "/devices", body)
                          : api.request("PUT", "devices/" + deviceId, body))
            .then(
                data
                -> {
                    registering = false;
                    try {
                        if (api.getUserId().equals(userId))
                            settings.setDeviceId(Api.parse(data).getString("id"));
                    } catch (JSONException exception) {
                        Log.e(context.getPackageName(), "Can't parse device");
                    }
                },
                exception -> {
                    registering = false;
                    // The device was removed on another device, create it again
                    if (deviceId != null && Api.getStatus(exception) == 404) {
                        settings.setDeviceId(null);
                        register(context);
                        return;
                    }
                    if (Api.isUnauthorized(exception))
                        api.clearSession();
                    Log.e(context.getPackageName(), "Can't save device", exception);
                })
            .fetch();
    }

    // The old token stops working, the server forgets it when sending to it fails
    public static void unregister() {
        if (isEnabled())
            FirebaseMessaging.getInstance().deleteToken();
    }
}

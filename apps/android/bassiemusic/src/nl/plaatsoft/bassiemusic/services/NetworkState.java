/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.ArrayList;
import java.util.List;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Handler;
import android.os.Looper;

import org.jspecify.annotations.Nullable;

/** Whether there is a network, the server can also be on a network without internet */
public final class NetworkState {
    private static @Nullable NetworkState instance;

    private final List<Runnable> listeners = new ArrayList<>();
    private boolean isOnline;
    private boolean isUnmetered;

    private NetworkState(Context context) {
        var connectivityManager = context.getSystemService(ConnectivityManager.class);
        var network = connectivityManager.getActiveNetwork();
        update(network != null ? connectivityManager.getNetworkCapabilities(network) : null);
        connectivityManager.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {
            @Override
            public void onCapabilitiesChanged(Network network, NetworkCapabilities capabilities) {
                update(capabilities);
            }

            @Override
            public void onLost(Network network) {
                update(null);
            }
        }, new Handler(Looper.getMainLooper()));
    }

    public static NetworkState getInstance(Context context) {
        if (instance == null)
            instance = new NetworkState(context.getApplicationContext());
        return instance;
    }

    public void addListener(Runnable listener) {
        listeners.add(listener);
    }

    public boolean isOnline() {
        return isOnline;
    }

    /** Whether the network has no data limit, like most Wi-Fi networks */
    public boolean isUnmetered() {
        return isUnmetered;
    }

    private void update(@Nullable NetworkCapabilities capabilities) {
        var isOnline = capabilities != null;
        var isUnmetered =
            capabilities != null && capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED);
        if (isOnline == this.isOnline && isUnmetered == this.isUnmetered)
            return;
        this.isOnline = isOnline;
        this.isUnmetered = isUnmetered;
        for (var listener : listeners)
            listener.run();
    }
}

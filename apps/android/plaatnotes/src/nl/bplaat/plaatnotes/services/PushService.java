/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.services;

import java.util.Objects;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;

import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;

import nl.bplaat.plaatnotes.Push;
import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.activities.DropActivity;

public class PushService extends FirebaseMessagingService {
    @Override
    @SuppressWarnings("deprecation")
    public void onNewToken(String token) {
        Push.register(this);
    }

    // Firebase shows the notifications while the app is in the background, this shows them while it's open
    @Override
    public void onMessageReceived(RemoteMessage message) {
        var notification = message.getNotification();
        if (notification == null)
            return;
        DropActivity.notifyChanged();
        // The same tag as the notifications that Firebase shows, so opening the drop removes it
        var dropId = message.getData().get("dropId");
        getSystemService(NotificationManager.class)
            .notify(dropId, 0,
                new Notification.Builder(this, Push.CHANNEL_ID)
                    .setSmallIcon(R.drawable.ic_notification)
                    .setColor(getColor(R.color.ic_launcher_background_color))
                    .setContentTitle(notification.getTitle())
                    .setContentText(notification.getBody())
                    .setAutoCancel(true)
                    .setContentIntent(PendingIntent.getActivity(this, Objects.hashCode(dropId),
                        new Intent(this, DropActivity.class), PendingIntent.FLAG_IMMUTABLE))
                    .build());
    }
}

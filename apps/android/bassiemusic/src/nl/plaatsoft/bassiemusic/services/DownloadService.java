/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import java.util.Objects;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.Build;
import android.os.SystemClock;
import android.util.Log;

import nl.plaatsoft.bassiemusic.R;

import org.jspecify.annotations.Nullable;

/**
 * Keeps the app alive while it downloads. Since Android 14 it is a data transfer job of the user, which has no time
 * limit and waits for the right network. On older versions it is a started foreground service.
 */
public class DownloadService extends JobService {
    private static final String TAG = "DownloadService";
    private static final int ID = 2;
    private static final String CHANNEL_ID = "downloads";
    private static final int NOTIFICATION_INTERVAL = 1000;

    private final Runnable downloadsListener = this::updateNotification;
    private @SuppressWarnings({"null", "NullAway.Init"}) Downloads downloads;
    private @Nullable JobParameters job;
    private long notificationTime = 0;

    static void start(Context context, boolean isWifiOnly) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            // The server can be on a network without internet or behind a VPN
            var network = new NetworkRequest.Builder().clearCapabilities();
            if (isWifiOnly)
                network.addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED);
            var result = context.getSystemService(JobScheduler.class)
                             .schedule(new JobInfo.Builder(ID, new ComponentName(context, DownloadService.class))
                                     .setUserInitiated(true)
                                     .setRequiredNetwork(network.build())
                                     .build());
            if (result != JobScheduler.RESULT_SUCCESS)
                Log.w(TAG, "The downloads wait until the app is opened");
            return;
        }
        try {
            context.startForegroundService(new Intent(context, DownloadService.class));
        } catch (IllegalStateException exception) {
            // Since Android 12 it can only start while the app is visible
            Log.w(TAG, "The downloads wait until the app is opened", exception);
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        getSystemService(NotificationManager.class)
            .createNotificationChannel(new NotificationChannel(
                CHANNEL_ID, getString(R.string.downloads_channel_label), NotificationManager.IMPORTANCE_LOW));
        downloads = LibraryService.getInstance(this).downloads();
        downloads.addListener(downloadsListener);
    }

    @Override
    public void onDestroy() {
        downloads.removeListener(downloadsListener);
        super.onDestroy();
    }

    // MARK: Foreground service
    @Override
    public int onStartCommand(@Nullable Intent intent, int flags, int startId) {
        startForeground(ID, createNotification());
        if (!downloads.isRunning()) {
            downloads.run(() -> {
                stopForeground(STOP_FOREGROUND_REMOVE);
                stopSelf();
            });
        }
        return START_NOT_STICKY;
    }

    // MARK: Job
    @Override
    public boolean onStartJob(JobParameters job) {
        this.job = job;
        updateNotification();
        LibraryService.getInstance(this).whenLoaded(() -> {
            if (Objects.equals(this.job, job))
                downloads.run(() -> onStopped(job));
        });
        return true;
    }

    private void onStopped(JobParameters job) {
        // The system already knows it when it stopped the job itself
        if (!Objects.equals(this.job, job))
            return;
        this.job = null;
        // Try it again later when there was an error on the network
        jobFinished(job, downloads.getErrorId() == R.string.downloads_error_message);
    }

    // The network is gone or has a data limit, the system starts the job again when it is back
    @Override
    public boolean onStopJob(JobParameters job) {
        this.job = null;
        downloads.stop();
        return true;
    }

    // MARK: Notification
    private void updateNotification() {
        var time = SystemClock.elapsedRealtime();
        if (time - notificationTime < NOTIFICATION_INTERVAL)
            return;
        var job = this.job;
        if (job != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
            setNotification(job, ID, createNotification(), JOB_END_NOTIFICATION_POLICY_REMOVE);
        else if (job == null && downloads.isRunning())
            getSystemService(NotificationManager.class).notify(ID, createNotification());
        else
            return;
        notificationTime = time;
    }

    private Notification createNotification() {
        var total = downloads.getTotalCount();
        return new Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_download)
            .setContentTitle(getString(R.string.downloads_notification_label))
            .setContentText(getString(R.string.downloads_progress_label, total - downloads.getRemainingCount(), total))
            .setProgress(100, (int)(downloads.getProgress() * 100), total == 0)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(PendingIntent.getActivity(this, 0,
                Objects.requireNonNull(getPackageManager().getLaunchIntentForPackage(getPackageName())),
                PendingIntent.FLAG_IMMUTABLE))
            .build();
    }
}

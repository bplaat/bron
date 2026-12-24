/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import java.util.concurrent.CountDownLatch;

import android.app.AlertDialog;
import android.media.MediaScannerConnection;
import android.os.Build;
import android.webkit.MimeTypeMap;
import android.widget.ArrayAdapter;
import android.widget.ListView;
import android.widget.ProgressBar;
import android.widget.TextView;
import androidx.activity.ComponentActivity;

import nl.plaatsoft.bassiemusic.R;

/** Rescans all storage volumes into the Android media store, dismissing the dialog stops the scan */
public class RescanDialog {
    private final ComponentActivity activity;
    private final AlertDialog dialog;
    private final ProgressBar progressBar;
    private final TextView statusLabel;
    private final ArrayAdapter<String> pathsAdapter;
    private final Thread thread = new Thread(this::run, "rescan");

    private RescanDialog(ComponentActivity activity) {
        this.activity = activity;
        dialog = new AlertDialog.Builder(activity)
                     .setTitle(R.string.rescan_title_label)
                     .setView(R.layout.dialog_rescan)
                     .setNegativeButton(R.string.rescan_cancel_button, null)
                     .setOnDismissListener(dialog -> thread.interrupt())
                     .create();
        dialog.setCanceledOnTouchOutside(false);
        dialog.show();

        progressBar = Objects.requireNonNull(dialog.findViewById(R.id.rescan_progress));
        statusLabel = Objects.requireNonNull(dialog.findViewById(R.id.rescan_status_label));
        pathsAdapter = new ArrayAdapter<>(dialog.getContext(), R.layout.item_rescan_path);
        ListView pathsList = Objects.requireNonNull(dialog.findViewById(R.id.rescan_paths_list));
        pathsList.setAdapter(pathsAdapter);
    }

    public static AlertDialog show(ComponentActivity activity) {
        var rescanDialog = new RescanDialog(activity);
        rescanDialog.thread.start();
        return rescanDialog.dialog;
    }

    private void run() {
        try {
            var directories = new ArrayList<File>();
            for (var filesDir : activity.getExternalFilesDirs(null)) {
                // The volume of an ejected SD card is null
                if (filesDir != null) {
                    var path = filesDir.getPath();
                    var root = new File(path.substring(0, path.indexOf("/Android/")));
                    collectDirectories(root, directories);
                    directories.add(root);
                }
            }

            for (var i = 0; i < directories.size(); i++) {
                var directory = directories.get(i);
                var progress = i;
                activity.runOnUiThread(() -> {
                    progressBar.setIndeterminate(false);
                    progressBar.setMax(directories.size());
                    progressBar.setProgress(progress);
                    statusLabel.setText(directory.getPath());
                });
                var paths = scanDirectory(directory);
                activity.runOnUiThread(() -> pathsAdapter.addAll(paths));
            }
            activity.runOnUiThread(this::onFinished);
        } catch (InterruptedException exception) {
            // The dialog is dismissed
        }
    }

    // Collect the deepest directories first, a scan is recursive and can't be stopped halfway. The
    // scan of a parent is fast because it skips the files that are already scanned.
    private static void collectDirectories(File parent, List<File> directories) throws InterruptedException {
        if (Thread.interrupted())
            throw new InterruptedException();
        var children =
            parent.listFiles(file -> file.isDirectory() && !file.isHidden() && !new File(file, ".nomedia").exists());
        if (children == null)
            return;
        for (var child : children) {
            collectDirectories(child, directories);
            directories.add(child);
        }
    }

    private List<String> scanDirectory(File directory) throws InterruptedException {
        // Since Android 11 new files are only visible to the app after they are scanned
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
            scanPaths(List.of(directory.getPath()));

        var paths = new ArrayList<String>();
        var files = directory.listFiles(file -> file.isFile() && isAudio(file));
        if (files != null) {
            for (var file : files)
                paths.add(file.getPath());
        }

        // Older versions can only scan files
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q && !paths.isEmpty())
            scanPaths(paths);
        return paths;
    }

    private void scanPaths(List<String> paths) throws InterruptedException {
        var latch = new CountDownLatch(paths.size());
        MediaScannerConnection.scanFile(
            activity.getApplicationContext(), paths.toArray(new String[0]), null, (path, uri) -> latch.countDown());
        latch.await();
    }

    private static boolean isAudio(File file) {
        var name = file.getName();
        var extension = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        var mimeType = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        return mimeType != null && mimeType.startsWith("audio/");
    }

    private void onFinished() {
        var count = pathsAdapter.getCount();
        progressBar.setProgress(progressBar.getMax());
        statusLabel.setText(activity.getResources().getQuantityString(R.plurals.rescan_finished_label, count, count));
        dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setText(R.string.rescan_close_button);
    }
}

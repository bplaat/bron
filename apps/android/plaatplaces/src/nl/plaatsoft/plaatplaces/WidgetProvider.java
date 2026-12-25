/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.widget.RemoteViews;

/// A home screen widget with the travel map and the number of visited countries
public class WidgetProvider extends AppWidgetProvider {
    private static final ExecutorService executor = Executors.newSingleThreadExecutor();

    @Override
    public void onUpdate(Context context, AppWidgetManager appWidgetManager, int[] appWidgetIds) {
        var pendingResult = goAsync();
        update(context, appWidgetManager, appWidgetIds, pendingResult::finish);
    }

    public static void updateAllWidgets(Context context) {
        var appWidgetManager = AppWidgetManager.getInstance(context);
        var ids = appWidgetManager.getAppWidgetIds(new ComponentName(context, WidgetProvider.class));
        if (ids.length > 0)
            update(context, appWidgetManager, ids, () -> {});
    }

    /// Reads the places on the main thread and renders the map in the background
    private static void update(Context context, AppWidgetManager appWidgetManager, int[] ids, Runnable done) {
        MapData.load(context, data -> {
            var places = Places.get(context);
            var stats = Stats.compute(data, places, places.getTrips());
            var area = ShareImage.visitedArea(data, places, 800f / 380);
            var style = new MapRenderer(context).snapshotStyle(data, places);
            executor.execute(() -> {
                try {
                    var map = ShareImage.renderMap(context, data, style, area, 800, 380);
                    var views = new RemoteViews(context.getPackageName(), R.layout.widget_plaatplaces);
                    views.setImageViewBitmap(R.id.widget_map, map);
                    views.setTextViewText(R.id.widget_label,
                        context.getResources().getQuantityString(R.plurals.widget_countries, stats.countries(),
                            stats.countries(), Math.round(stats.worldPercent())));
                    var intent = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
                    views.setOnClickPendingIntent(
                        R.id.widget_root, PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE));
                    appWidgetManager.updateAppWidget(ids, views);
                } finally {
                    done.run();
                }
            });
        });
    }
}

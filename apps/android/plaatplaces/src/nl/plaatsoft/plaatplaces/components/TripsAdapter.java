/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;

import java.time.format.DateTimeFormatter;
import java.time.format.FormatStyle;
import java.util.function.Consumer;

import android.content.Context;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.models.Trip;

public class TripsAdapter extends ItemAdapter<Trip> {
    private static final int[] TRANSPORT_ICONS = {R.drawable.ic_airplane, R.drawable.ic_car, R.drawable.ic_train,
        R.drawable.ic_ferry, R.drawable.ic_bus, R.drawable.ic_bike, R.drawable.ic_walk};

    private final Context context;
    private final MapData data;
    private final Consumer<Trip> onTripClick;

    public TripsAdapter(Context context, MapData data, Consumer<Trip> onTripClick) {
        super(Trip::id);
        this.context = context;
        this.data = data;
        this.onTripClick = onTripClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Trip> trip) {
        var view = LayoutInflater.from(context).inflate(R.layout.item_trip, parent, false);
        var transports = context.getResources().getStringArray(R.array.transports);
        bind(view.<ImageView>findViewById(R.id.trip_icon), ImageView::setImageResource,
            () -> TRANSPORT_ICONS[trip.get().transport()]);
        text(view.findViewById(R.id.trip_name), () -> trip.get().name());
        text(view.findViewById(R.id.trip_details),
            () -> formatDates(context, trip.get()) + ", " + transports[trip.get().transport()]);
        TextView flags = view.findViewById(R.id.trip_flags);
        var flagsText = computed(() -> {
            var text = new StringBuilder();
            for (var code : trip.get().countries()) {
                var country = data.getCountry(code);
                if (country != null)
                    text.append(country.flag()).append(' ');
            }
            return text.toString().trim();
        });
        text(flags, flagsText);
        visible(flags, () -> !flagsText.get().isEmpty());
        view.setOnClickListener(v -> onTripClick.accept(trip.peek()));
        return view;
    }

    public static int transportIcon(int transport) {
        return TRANSPORT_ICONS[transport];
    }

    /// The dates of a trip with its length, like "12 May 2025 - 19 May 2025, 8 days"
    public static String formatDates(Context context, Trip trip) {
        var startDate = trip.startDate();
        if (startDate == null)
            return context.getString(R.string.trip_no_dates);
        var formatter = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM);
        var endDate = trip.endDate();
        var dates = endDate != null && !endDate.equals(startDate)
            ? formatter.format(startDate) + " - " + formatter.format(endDate)
            : formatter.format(startDate);
        var days = (int)trip.days();
        return dates + ", " + context.getResources().getQuantityString(R.plurals.days, days, days);
    }
}

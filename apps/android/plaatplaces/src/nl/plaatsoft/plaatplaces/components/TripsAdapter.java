/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import java.time.format.DateTimeFormatter;
import java.time.format.FormatStyle;
import java.util.ArrayList;
import java.util.List;

import android.annotation.SuppressLint;
import android.content.Context;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.R;
import nl.plaatsoft.plaatplaces.models.Trip;

public class TripsAdapter extends RecyclerView.Adapter<TripsAdapter.ViewHolder> {
    private static final int[] TRANSPORT_ICONS = {R.drawable.ic_airplane, R.drawable.ic_car, R.drawable.ic_train,
        R.drawable.ic_ferry, R.drawable.ic_bus, R.drawable.ic_bike, R.drawable.ic_walk};

    public interface OnTripClickListener {
        void onTripClick(Trip trip);
    }

    public static class ViewHolder extends RecyclerView.ViewHolder {
        final ImageView icon;
        final TextView name;
        final TextView details;
        final TextView flags;

        ViewHolder(View view) {
            super(view);
            icon = view.findViewById(R.id.trip_icon);
            name = view.findViewById(R.id.trip_name);
            details = view.findViewById(R.id.trip_details);
            flags = view.findViewById(R.id.trip_flags);
        }
    }

    private final Context context;
    private final MapData data;
    private final OnTripClickListener listener;
    private final String[] transports;
    private List<Trip> trips = new ArrayList<>();

    public TripsAdapter(Context context, MapData data, OnTripClickListener listener) {
        this.context = context;
        this.data = data;
        this.listener = listener;
        transports = context.getResources().getStringArray(R.array.transports);
    }

    @SuppressLint("NotifyDataSetChanged")
    public void setTrips(List<Trip> trips) {
        this.trips = trips;
        notifyDataSetChanged();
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

    @Override
    public int getItemCount() {
        return trips.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_trip, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var trip = trips.get(position);
        holder.icon.setImageResource(TRANSPORT_ICONS[trip.transport()]);
        holder.name.setText(trip.name());
        holder.details.setText(formatDates(context, trip) + ", " + transports[trip.transport()]);
        var flags = new StringBuilder();
        for (var code : trip.countries()) {
            var country = data.getCountry(code);
            if (country != null)
                flags.append(country.flag()).append(' ');
        }
        holder.flags.setText(flags.toString().trim());
        holder.flags.setVisibility(flags.length() > 0 ? View.VISIBLE : View.GONE);
        holder.itemView.setOnClickListener(view -> listener.onTripClick(trip));
    }
}

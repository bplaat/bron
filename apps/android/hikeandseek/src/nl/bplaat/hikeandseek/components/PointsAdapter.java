/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.components;

import java.util.ArrayList;
import java.util.List;

import android.annotation.SuppressLint;
import android.content.res.ColorStateList;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.models.Place;
import nl.bplaat.hikeandseek.models.Point;

/// The checkpoints of a sheet under a header view
public class PointsAdapter extends RecyclerView.Adapter<RecyclerView.ViewHolder> {
    private static final int TYPE_HEADER = 0;
    private static final int TYPE_POINT = 1;

    public interface OnPointClickListener {
        void onPointClick(int index);
        void onPointMapClick(int index);
    }

    private static class HeaderHolder extends RecyclerView.ViewHolder {
        HeaderHolder(View view) {
            super(view);
        }
    }

    private static class PointHolder extends RecyclerView.ViewHolder {
        final TextView id;
        final TextView description;
        final TextView details;
        final TextView warning;
        final View mapButton;

        PointHolder(View view) {
            super(view);
            id = view.findViewById(R.id.point_id);
            description = view.findViewById(R.id.point_description);
            details = view.findViewById(R.id.point_details);
            warning = view.findViewById(R.id.point_warning);
            mapButton = view.findViewById(R.id.point_map_button);
        }
    }

    private final View header;
    private final OnPointClickListener listener;
    private List<Point> points = new ArrayList<>();
    private List<Place> places = new ArrayList<>();
    private boolean isComplete = false;
    private List<Integer> shown = new ArrayList<>();

    public PointsAdapter(View header, OnPointClickListener listener) {
        this.header = header;
        this.listener = listener;
    }

    /// Show the points with the shown indexes, places that are not complete show the digits of the sheet
    @SuppressLint("NotifyDataSetChanged")
    public void setPoints(List<Point> points, List<Place> places, boolean isComplete, List<Integer> shown) {
        this.points = points;
        this.places = places;
        this.isComplete = isComplete;
        this.shown = shown;
        notifyDataSetChanged();
    }

    /// Why a point should be compared with the sheet, 0 when it looks right
    public static int warningOf(Point point, Place place) {
        if (place.duplicate())
            return R.string.point_duplicate_warning;
        if (place.outlier())
            return R.string.point_outlier_warning;
        return point.uncertain() ? R.string.point_uncertain_warning : 0;
    }

    /// The position in the list of a point, -1 when it is not shown
    public int positionOf(int index) {
        var position = shown.indexOf(index);
        return position == -1 ? -1 : position + 1;
    }

    @Override
    public int getItemCount() {
        return shown.size() + 1;
    }

    @Override
    public int getItemViewType(int position) {
        return position == 0 ? TYPE_HEADER : TYPE_POINT;
    }

    @Override
    public RecyclerView.ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        if (viewType == TYPE_HEADER)
            return new HeaderHolder(header);
        return new PointHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_point, parent, false));
    }

    @Override
    public void onBindViewHolder(RecyclerView.ViewHolder holder, int position) {
        if (!(holder instanceof PointHolder pointHolder))
            return;
        int index = shown.get(position - 1);
        var point = points.get(index);
        var place = places.get(index);
        var context = holder.itemView.getContext();
        pointHolder.id.setText(point.id());
        pointHolder.id.setBackgroundTintList(ColorStateList.valueOf(place.color()));
        pointHolder.description.setText(point.description());
        pointHolder.description.setVisibility(point.description().isEmpty() ? View.GONE : View.VISIBLE);
        pointHolder.details.setText(isComplete && point.isRd()
                ? context.getString(R.string.point_details, place.x(), place.y())
                : point.x() + " " + point.y());
        var warning = warningOf(point, place);
        if (warning != 0)
            pointHolder.warning.setText(warning);
        pointHolder.warning.setVisibility(warning != 0 ? View.VISIBLE : View.GONE);
        pointHolder.itemView.setOnClickListener(view -> listener.onPointClick(index));
        pointHolder.mapButton.setOnClickListener(view -> listener.onPointMapClick(index));
    }
}

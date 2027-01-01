/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

import android.content.res.ColorStateList;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.models.Place;
import nl.bplaat.hikeandseek.models.Point;
import nl.plaatsoft.android.signals.Computed;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;

import org.jspecify.annotations.Nullable;

/// The checkpoints of a sheet under a header view
public class PointsAdapter extends ItemAdapter<PointsAdapter.Row> {
    public interface OnPointClickListener {
        void onPointClick(int index);
        void onPointMapClick(int index);
    }

    /// The header with index -1 or a point with its place, places that are not complete show the digits of the sheet
    public static record Row(int index, @Nullable Point point, @Nullable Place place, boolean isComplete) {}

    private final View header;
    private final OnPointClickListener listener;

    public PointsAdapter(View header, OnPointClickListener listener) {
        super(Row::index);
        this.header = header;
        this.listener = listener;
    }

    @Override
    protected int viewType(Row row) {
        return row.index() == -1 ? 0 : 1;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Row> row) {
        if (row.peek().index() == -1)
            return header;
        var context = parent.getContext();
        var view = LayoutInflater.from(context).inflate(R.layout.item_point, parent, false);
        Computed<Point> point = computed(() -> Objects.requireNonNull(row.get().point()));
        Computed<Place> place = computed(() -> Objects.requireNonNull(row.get().place()));
        TextView id = view.findViewById(R.id.point_id);
        text(id, () -> point.get().id());
        bind(id,
            (target, color) -> target.setBackgroundTintList(ColorStateList.valueOf(color)), () -> place.get().color());
        TextView description = view.findViewById(R.id.point_description);
        text(description, () -> point.get().description());
        visible(description, () -> !point.get().description().isEmpty());
        text(view.findViewById(R.id.point_details),
            ()
                -> row.get().isComplete() && point.get().isRd()
                ? context.getString(R.string.point_details, place.get().x(), place.get().y())
                : point.get().x() + " " + point.get().y());
        TextView warning = view.findViewById(R.id.point_warning);
        var warningText = computed(() -> warningOf(point.get(), place.get()));
        bind(warning, (target, text) -> {
            if (text != 0)
                target.setText(text);
        }, warningText);
        visible(warning, () -> warningText.get() != 0);
        view.setOnClickListener(v -> listener.onPointClick(row.peek().index()));
        view.findViewById(R.id.point_map_button).setOnClickListener(v -> listener.onPointMapClick(row.peek().index()));
        return view;
    }

    /// Show the points with the shown indexes, places that are not complete show the digits of the sheet
    public void setPoints(List<Point> points, List<Place> places, boolean isComplete, List<Integer> shown) {
        var rows = new ArrayList<Row>();
        rows.add(new Row(-1, null, null, false));
        for (var index : shown)
            rows.add(new Row(index, points.get(index), places.get(index), isComplete));
        submit(rows);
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
        var rows = getItems();
        for (var position = 0; position < rows.size(); position++) {
            if (rows.get(position).index() == index)
                return position;
        }
        return -1;
    }
}

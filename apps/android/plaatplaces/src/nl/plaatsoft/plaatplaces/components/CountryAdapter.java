/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;

import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.CheckBox;
import android.widget.TextView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.plaatplaces.R;

/// The header of a country with sections of regions, cities and airports that can be checked as visited
public class CountryAdapter extends ItemAdapter<CountryAdapter.Row> {
    public static final int KIND_HEADER = 0;
    public static final int KIND_SECTION = 1;
    public static final int KIND_ITEM = 2;

    /// The header, a section title or a place of a type that can be checked
    public static record Row(int kind, int type, String code, String label, String details, boolean checked) {
        public static Row header() {
            return new Row(KIND_HEADER, 0, "", "", "", false);
        }

        public static Row section(int type, String label) {
            return new Row(KIND_SECTION, type, "", label, "", false);
        }
    }

    private final View header;
    private final Consumer<Row> onItemClick;

    public CountryAdapter(View header, Consumer<Row> onItemClick) {
        super(row -> row.kind() + ":" + row.type() + ":" + row.code());
        this.header = header;
        this.onItemClick = onItemClick;
    }

    @Override
    protected int viewType(Row row) {
        return row.kind();
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Row> row) {
        var kind = row.peek().kind();
        if (kind == KIND_HEADER)
            return header;
        var inflater = LayoutInflater.from(parent.getContext());
        if (kind == KIND_SECTION) {
            var view = (TextView)inflater.inflate(R.layout.item_section, parent, false);
            text(view, () -> row.get().label());
            return view;
        }

        var view = inflater.inflate(R.layout.item_place, parent, false);
        view.findViewById(R.id.place_flag).setVisibility(View.GONE);
        view.findViewById(R.id.place_status).setVisibility(View.GONE);
        text(view.findViewById(R.id.place_name), () -> row.get().label());
        TextView details = view.findViewById(R.id.place_details);
        text(details, () -> row.get().details());
        visible(details, () -> !row.get().details().isEmpty());
        CheckBox check = view.findViewById(R.id.place_check);
        check.setVisibility(View.VISIBLE);
        bind(check, CheckBox::setChecked, () -> row.get().checked());
        view.setOnClickListener(v -> onItemClick.accept(row.peek()));
        return view;
    }
}

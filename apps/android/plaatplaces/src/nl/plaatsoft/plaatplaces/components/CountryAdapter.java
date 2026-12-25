/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import java.util.ArrayList;
import java.util.List;

import android.annotation.SuppressLint;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.CheckBox;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.plaatplaces.R;

/// The header of a country with sections of regions, cities and airports that can be checked as visited
public class CountryAdapter extends RecyclerView.Adapter<RecyclerView.ViewHolder> {
    private static final int VIEW_HEADER = 0;
    private static final int VIEW_SECTION = 1;
    private static final int VIEW_ITEM = 2;

    /// A section title or a place that can be checked, items have a type and code
    public static record Row(boolean section, String label, String details, int type, String code, boolean checked) {
        public static Row section(String label) {
            return new Row(true, label, "", 0, "", false);
        }
    }

    public interface OnItemClickListener {
        void onItemClick(Row row);
    }

    private static class ItemViewHolder extends RecyclerView.ViewHolder {
        final TextView name;
        final TextView details;
        final CheckBox check;

        ItemViewHolder(View view) {
            super(view);
            view.findViewById(R.id.place_flag).setVisibility(View.GONE);
            view.findViewById(R.id.place_status).setVisibility(View.GONE);
            name = view.findViewById(R.id.place_name);
            details = view.findViewById(R.id.place_details);
            check = view.findViewById(R.id.place_check);
            check.setVisibility(View.VISIBLE);
        }
    }

    private final View header;
    private final OnItemClickListener listener;
    private List<Row> rows = new ArrayList<>();

    public CountryAdapter(View header, OnItemClickListener listener) {
        this.header = header;
        this.listener = listener;
    }

    @SuppressLint("NotifyDataSetChanged")
    public void setRows(List<Row> rows) {
        this.rows = rows;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return rows.size() + 1;
    }

    @Override
    public int getItemViewType(int position) {
        if (position == 0)
            return VIEW_HEADER;
        return rows.get(position - 1).section() ? VIEW_SECTION : VIEW_ITEM;
    }

    @Override
    public RecyclerView.ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var inflater = LayoutInflater.from(parent.getContext());
        if (viewType == VIEW_HEADER)
            return new RecyclerView.ViewHolder(header) {};
        if (viewType == VIEW_SECTION)
            return new RecyclerView.ViewHolder(inflater.inflate(R.layout.item_section, parent, false)) {};
        return new ItemViewHolder(inflater.inflate(R.layout.item_place, parent, false));
    }

    @Override
    public void onBindViewHolder(RecyclerView.ViewHolder holder, int position) {
        if (position == 0)
            return;
        var row = rows.get(position - 1);
        if (holder instanceof ItemViewHolder itemHolder) {
            itemHolder.name.setText(row.label());
            itemHolder.details.setText(row.details());
            itemHolder.details.setVisibility(row.details().isEmpty() ? View.GONE : View.VISIBLE);
            itemHolder.check.setChecked(row.checked());
            itemHolder.itemView.setOnClickListener(view -> listener.onItemClick(row));
        } else {
            ((TextView)holder.itemView).setText(row.label());
        }
    }
}

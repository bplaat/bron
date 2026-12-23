/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.components;

import java.util.ArrayList;
import java.util.List;

import android.annotation.SuppressLint;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.models.Sheet;

public class SheetsAdapter extends RecyclerView.Adapter<SheetsAdapter.ViewHolder> {
    public interface OnSheetClickListener {
        void onSheetClick(Sheet sheet);
    }

    public static class ViewHolder extends RecyclerView.ViewHolder {
        final TextView name;
        final TextView details;

        ViewHolder(View view) {
            super(view);
            name = view.findViewById(R.id.sheet_name);
            details = view.findViewById(R.id.sheet_details);
        }
    }

    private final OnSheetClickListener listener;
    private List<Sheet> sheets = new ArrayList<>();

    public SheetsAdapter(OnSheetClickListener listener) {
        this.listener = listener;
    }

    @SuppressLint("NotifyDataSetChanged")
    public void setSheets(List<Sheet> sheets) {
        this.sheets = sheets;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return sheets.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_sheet, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var sheet = sheets.get(position);
        holder.name.setText(sheet.name);
        var count = sheet.points.size();
        holder.details.setText(holder.itemView.getResources().getQuantityString(R.plurals.checkpoints, count, count)
            + ", " + Sheet.formatDate(sheet.createdAt));
        holder.itemView.setOnClickListener(view -> listener.onSheetClick(sheet));
    }
}

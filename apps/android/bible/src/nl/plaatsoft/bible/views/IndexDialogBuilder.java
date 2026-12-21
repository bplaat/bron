/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import java.util.List;

import android.app.AlertDialog;
import android.content.Context;
import android.view.LayoutInflater;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.R;

// A grid of chapter or song numbers that opens with the active number centered
public class IndexDialogBuilder extends AlertDialog.Builder {
    public static interface OnResultListener {
        void onResult(int position);
    }

    private static final int COLUMN_COUNT = 6;

    private static class Adapter extends RecyclerView.Adapter<Adapter.ViewHolder> {
        static class ViewHolder extends RecyclerView.ViewHolder {
            private final TextView button;

            ViewHolder(TextView button) {
                super(button);
                this.button = button;
            }
        }

        private final List<String> labels;
        private final int activePosition;
        private final OnResultListener onResultListener;

        Adapter(List<String> labels, int activePosition, OnResultListener onResultListener) {
            this.labels = labels;
            this.activePosition = activePosition;
            this.onResultListener = onResultListener;
        }

        @Override
        public int getItemCount() {
            return labels.size();
        }

        @Override
        public int getItemViewType(int position) {
            return position == activePosition ? 1 : 0;
        }

        @Override
        public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
            return new ViewHolder((TextView)LayoutInflater.from(parent.getContext())
                    .inflate(viewType == 1 ? R.layout.item_index_active : R.layout.item_index, parent, false));
        }

        @Override
        public void onBindViewHolder(ViewHolder holder, int position) {
            holder.button.setText(labels.get(position));
            holder.button.setOnClickListener(view -> onResultListener.onResult(holder.getBindingAdapterPosition()));
        }
    }

    @SuppressWarnings("this-escape")
    public IndexDialogBuilder(
        Context context, int titleId, List<String> labels, int activePosition, OnResultListener onResultListener) {
        super(context);
        setTitle(titleId);

        var list = (RecyclerView)LayoutInflater.from(context).inflate(R.layout.dialog_index, null, false);
        var layoutManager = new GridLayoutManager(context, COLUMN_COUNT);
        list.setLayoutManager(layoutManager);
        list.setAdapter(new Adapter(labels, activePosition, onResultListener));
        setView(list);

        // Center the row of the active number once the dialog has its size
        if (activePosition != -1) {
            list.post(() -> {
                var rowHeight = context.getResources().getDimensionPixelSize(R.dimen.index_dialog_item_height);
                layoutManager.scrollToPositionWithOffset(activePosition, (list.getHeight() - rowHeight) / 2);
            });
        }
    }
}

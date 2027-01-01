/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import static nl.plaatsoft.android.signals.Bindings.text;

import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

import android.app.AlertDialog;
import android.content.Context;
import android.view.LayoutInflater;
import android.widget.TextView;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.bible.R;

// A grid of chapter or song numbers that opens with the active number centered
public class IndexDialogBuilder extends AlertDialog.Builder {
    public static interface OnResultListener {
        void onResult(int position);
    }

    private static final int COLUMN_COUNT = 6;

    private static record Cell(int position, String label, boolean active) {}

    @SuppressWarnings("this-escape")
    public IndexDialogBuilder(
        Context context, int titleId, List<String> labels, int activePosition, OnResultListener onResultListener) {
        super(context);
        setTitle(titleId);

        var list = (RecyclerView)LayoutInflater.from(context).inflate(R.layout.dialog_index, null, false);
        var layoutManager = new GridLayoutManager(context, COLUMN_COUNT);
        list.setLayoutManager(layoutManager);
        var adapter = new ItemAdapter<Cell>(Cell::position, cell -> cell.active() ? 1 : 0, (parent, cell) -> {
            var button = (TextView)LayoutInflater.from(context).inflate(
                cell.peek().active() ? R.layout.item_index_active : R.layout.item_index, parent, false);
            text(button, () -> cell.get().label());
            button.setOnClickListener(view -> onResultListener.onResult(cell.peek().position()));
            return button;
        });
        adapter.submit(IntStream.range(0, labels.size())
                .mapToObj(i -> new Cell(i, labels.get(i), i == activePosition))
                .collect(Collectors.toList()));
        list.setAdapter(adapter);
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

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.components;

import static nl.plaatsoft.android.signals.Bindings.text;

import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;

import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.models.Sheet;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;

public class SheetsAdapter extends ItemAdapter<Sheet> {
    private final Consumer<Sheet> onSheetClick;

    public SheetsAdapter(Consumer<Sheet> onSheetClick) {
        super(sheet -> sheet.id);
        this.onSheetClick = onSheetClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Sheet> sheet) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.item_sheet, parent, false);
        text(view.findViewById(R.id.sheet_name), () -> sheet.get().name);
        text(view.findViewById(R.id.sheet_details), () -> {
            var count = sheet.get().points.size();
            return view.getResources().getQuantityString(R.plurals.checkpoints, count, count) + ", "
                + Sheet.formatDate(sheet.get().createdAt);
        });
        view.setOnClickListener(v -> onSheetClick.accept(sheet.peek()));
        return view;
    }
}

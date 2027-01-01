/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Context;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.CheckedTextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.R;

public class CountriesDialogBuilder extends AlertDialog.Builder {
    private static class Adapter extends ItemAdapter<MapData.Country> {
        private final Signal<Set<String>> checked;

        Adapter(Signal<Set<String>> checked) {
            super(MapData.Country::code);
            this.checked = checked;
        }

        @Override
        protected View render(ViewGroup parent, ReadSignal<MapData.Country> country) {
            var view = (CheckedTextView)LayoutInflater.from(parent.getContext())
                           .inflate(R.layout.item_dialog_country, parent, false);
            text(view, () -> country.get().flag() + " " + country.get().name(parent.getContext()));
            bind(view, CheckedTextView::setChecked, () -> checked.get().contains(country.get().code()));
            view.setOnClickListener(v -> {
                var codes = new LinkedHashSet<>(checked.peek());
                var code = country.peek().code();
                if (!codes.remove(code))
                    codes.add(code);
                checked.set(codes);
            });
            return view;
        }
    }

    @SuppressWarnings("this-escape")
    public CountriesDialogBuilder(
        Context context, MapData data, List<String> countries, Consumer<List<String>> onResultListener) {
        super(context);
        Signal<Set<String>> checked = signal(new LinkedHashSet<>(countries));
        var query = signal("");
        var results = computed(() -> data.searchCountries(context, query.get()));

        var root = LayoutInflater.from(getContext()).inflate(R.layout.dialog_countries, null, false);
        input(root.findViewById(R.id.countries_dialog_search_input), query);
        RecyclerView list = root.findViewById(R.id.countries_dialog_list);
        var adapter = new Adapter(checked);
        list.setAdapter(adapter);
        effect(() -> adapter.submit(results.get(), () -> list.scrollToPosition(0)));
        visible(list, () -> !results.get().isEmpty());
        visible(root.findViewById(R.id.countries_dialog_empty), () -> results.get().isEmpty());

        setTitle(R.string.trip_add_country_button);
        setView(root);
        setPositiveButton(R.string.trip_countries_done_button,
            (dialog, which) -> onResultListener.accept(new ArrayList<>(checked.peek())));
        setNegativeButton(R.string.trip_cancel_button, null);
    }

    /// Pins the dialog to the top, so the search input doesn't move while the list gets shorter
    @Override
    public AlertDialog show() {
        var dialog = super.show();
        var window = dialog.getWindow();
        if (window != null)
            window.setGravity(Gravity.TOP);
        return dialog;
    }
}

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces.components;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;

import android.app.AlertDialog;
import android.content.Context;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.CheckedTextView;
import android.widget.EditText;
import android.widget.ListView;

import nl.plaatsoft.plaatplaces.MapData;
import nl.plaatsoft.plaatplaces.R;

import org.jspecify.annotations.Nullable;

/// A dialog to check countries in a searchable list, the result keeps the order the countries were checked in
public class CountriesDialogBuilder extends AlertDialog.Builder {
    private static class Adapter extends ArrayAdapter<MapData.Country> {
        private final Set<String> checked;

        Adapter(Context context, List<MapData.Country> countries, Set<String> checked) {
            super(context, R.layout.item_dialog_country, countries);
            this.checked = checked;
        }

        @Override
        public View getView(int position, @Nullable View convertView, ViewGroup parent) {
            var view = (CheckedTextView)super.getView(position, convertView, parent);
            var country = getItem(position);
            if (country != null) {
                view.setText(country.flag() + " " + country.name(getContext()));
                view.setChecked(checked.contains(country.code()));
            }
            return view;
        }
    }

    @SuppressWarnings("this-escape")
    public CountriesDialogBuilder(
        Context context, MapData data, List<String> countries, Consumer<List<String>> onResultListener) {
        super(context);
        var checked = new LinkedHashSet<>(countries);
        var adapter = new Adapter(getContext(), data.searchCountries(context, ""), checked);

        var root = LayoutInflater.from(getContext()).inflate(R.layout.dialog_countries, null, false);
        ListView list = root.findViewById(R.id.countries_dialog_list);
        list.setEmptyView(root.findViewById(R.id.countries_dialog_empty));
        list.setAdapter(adapter);
        list.setOnItemClickListener((parent, view, position, id) -> {
            var country = adapter.getItem(position);
            if (country == null)
                return;
            if (!checked.remove(country.code()))
                checked.add(country.code());
            adapter.notifyDataSetChanged();
        });

        EditText searchInput = root.findViewById(R.id.countries_dialog_search_input);
        searchInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                adapter.setNotifyOnChange(false);
                adapter.clear();
                adapter.addAll(data.searchCountries(context, text.toString()));
                adapter.notifyDataSetChanged();
                list.setSelection(0);
            }
        });

        setTitle(R.string.trip_add_country_button);
        setView(root);
        setPositiveButton(
            R.string.trip_countries_done_button, (dialog, which) -> onResultListener.accept(new ArrayList<>(checked)));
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

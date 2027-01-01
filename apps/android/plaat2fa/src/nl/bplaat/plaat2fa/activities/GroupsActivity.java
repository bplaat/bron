/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;

import java.util.ArrayList;

import android.app.AlertDialog;
import android.os.Bundle;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.EditText;
import android.widget.PopupMenu;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Sync;
import nl.bplaat.plaat2fa.Vault;
import nl.bplaat.plaat2fa.models.Group;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.ItemAdapter;

import org.jspecify.annotations.Nullable;

/// Add, rename, order and delete the groups of the accounts
public class GroupsActivity extends BaseActivity {
    /// A group with how many accounts it has
    private static record Row(Group group, long count) {}

    private final ItemAdapter<Row> adapter = new ItemAdapter<>(row -> row.group().id, (parent, row) -> {
        var view = LayoutInflater.from(this).inflate(R.layout.item_group, parent, false);
        text(view.findViewById(R.id.group_name), () -> row.get().group().name);
        text(view.findViewById(R.id.group_count), () -> getString(R.string.groups_accounts_label, row.get().count()));
        view.setOnClickListener(v -> openGroupMenu(v, row.peek().group()));
        return view;
    });

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_groups);
        RecyclerView groupsList = findViewById(R.id.groups_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), groupsList);
        vault = Vault.get(this);

        findViewById(R.id.groups_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.groups_add_button).setOnClickListener(view -> editGroup(null));
        groupsList.setAdapter(adapter);
        scope.run(() -> {
            var rows = computed(() -> {
                vault.version();
                var accounts = vault.getAccounts();
                var groups = new ArrayList<Row>();
                for (var group : vault.getGroups())
                    groups.add(
                        new Row(group, accounts.stream().filter(account -> group.id.equals(account.groupId)).count()));
                return groups;
            });
            effect(() -> adapter.submit(rows.get()));
            visible(findViewById(R.id.groups_empty_page), () -> rows.get().isEmpty());
        });
    }

    // Create a group or rename it
    private void editGroup(@Nullable Group group) {
        var builder = new AlertDialog.Builder(this);
        var view = LayoutInflater.from(builder.getContext()).inflate(R.layout.dialog_group, null);
        EditText nameInput = view.findViewById(R.id.group_name_input);
        if (group != null)
            nameInput.setText(group.name);
        var dialog = builder.setTitle(group != null ? R.string.groups_rename : R.string.groups_add_button)
                         .setView(view)
                         .setPositiveButton(R.string.groups_save_button,
                             (alert, which) -> {
                                 var name = nameInput.getText().toString().trim();
                                 if (name.isEmpty())
                                     return;
                                 var updated = group != null ? group.copy() : new Group();
                                 updated.name = name;
                                 vault.saveGroup(updated);
                                 Sync.run(this, null);
                             })
                         .setNegativeButton(R.string.groups_cancel_button, null)
                         .create();
        dialog.setOnShowListener(alert -> nameInput.requestFocus());
        dialog.show();
    }

    private void openGroupMenu(View view, Group group) {
        var menu = new PopupMenu(this, view, Gravity.END);
        menu.getMenuInflater().inflate(R.menu.group, menu.getMenu());
        menu.setOnMenuItemClickListener(item -> {
            var id = item.getItemId();
            if (id == R.id.menu_group_rename) {
                editGroup(group);
            } else if (id == R.id.menu_group_delete) {
                new AlertDialog.Builder(this)
                    .setTitle(R.string.groups_delete_alert_title_label)
                    .setMessage(getString(R.string.groups_delete_alert_message_label, group.name))
                    .setPositiveButton(R.string.groups_delete,
                        (dialog, which) -> {
                            vault.deleteGroup(group);
                            Sync.run(this, null);
                        })
                    .setNegativeButton(R.string.groups_cancel_button, null)
                    .show();
            } else {
                vault.moveGroup(group, id == R.id.menu_group_move_up ? -1 : 1);
                Sync.run(this, null);
            }
            return true;
        });
        menu.show();
    }
}

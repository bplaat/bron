/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.activities;

import java.util.ArrayList;
import java.util.List;

import android.annotation.SuppressLint;
import android.app.AlertDialog;
import android.os.Bundle;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.plaat2fa.R;
import nl.plaatsoft.plaat2fa.Sync;
import nl.plaatsoft.plaat2fa.Vault;
import nl.plaatsoft.plaat2fa.models.Group;

import org.jspecify.annotations.Nullable;

/// Add, rename, order and delete the groups of the accounts
public class GroupsActivity extends BaseActivity {
    private final GroupsAdapter adapter = new GroupsAdapter();
    private final Runnable onVaultChange = this::updateGroups;

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;
    private @SuppressWarnings({"null", "NullAway.Init"}) View emptyPage;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_groups);
        RecyclerView groupsList = findViewById(R.id.groups_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), groupsList);
        vault = Vault.get(this);

        findViewById(R.id.groups_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.groups_add_button).setOnClickListener(view -> editGroup(null));
        emptyPage = findViewById(R.id.groups_empty_page);
        groupsList.setAdapter(adapter);
        vault.addListener(onVaultChange);
        updateGroups();
    }

    @Override
    public void onDestroy() {
        super.onDestroy();
        vault.removeListener(onVaultChange);
    }

    private void updateGroups() {
        adapter.setGroups(vault.getGroups());
        emptyPage.setVisibility(adapter.getItemCount() == 0 ? View.VISIBLE : View.GONE);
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

    private class GroupsAdapter extends RecyclerView.Adapter<GroupsAdapter.ViewHolder> {
        private List<Group> groups = new ArrayList<>();

        private static class ViewHolder extends RecyclerView.ViewHolder {
            private final TextView name;
            private final TextView count;

            ViewHolder(View view) {
                super(view);
                name = view.findViewById(R.id.group_name);
                count = view.findViewById(R.id.group_count);
            }
        }

        // The lists are small, so they are bound again completely
        @SuppressLint("NotifyDataSetChanged")
        void setGroups(List<Group> groups) {
            this.groups = groups;
            notifyDataSetChanged();
        }

        @Override
        public int getItemCount() {
            return groups.size();
        }

        @Override
        public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
            return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_group, parent, false));
        }

        @Override
        public void onBindViewHolder(ViewHolder holder, int position) {
            var group = groups.get(position);
            holder.name.setText(group.name);
            var count = vault.getAccounts().stream().filter(account -> group.id.equals(account.groupId)).count();
            holder.count.setText(getString(R.string.groups_accounts_label, count));
            holder.itemView.setOnClickListener(view -> openGroupMenu(view, group));
        }
    }
}

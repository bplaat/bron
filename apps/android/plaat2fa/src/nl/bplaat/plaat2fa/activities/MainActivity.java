/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PersistableBundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.recyclerview.widget.RecyclerView;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.bplaat.plaat2fa.Importer;
import nl.bplaat.plaat2fa.Native;
import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.Sync;
import nl.bplaat.plaat2fa.Vault;
import nl.bplaat.plaat2fa.components.AccountsAdapter;
import nl.bplaat.plaat2fa.models.Account;
import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int TICK_INTERVAL = 1000;

    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final ActivityResultLauncher<Intent> scanLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
            var data = result.getData();
            var content = data != null ? data.getStringExtra(ScanActivity.EXTRA_CONTENT) : null;
            if (content != null)
                Importer.importContent(this, this.swipeRefresh, content);
        });
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            accountsAdapter.tick();
            handler.postDelayed(this, TICK_INTERVAL - System.currentTimeMillis() % TICK_INTERVAL);
        }
    };
    private final Runnable onVaultChange = this::updateAccounts;

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;
    private @SuppressWarnings({"null", "NullAway.Init"}) SwipeRefreshLayout swipeRefresh;
    private @SuppressWarnings({"null", "NullAway.Init"}) View addButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView title;
    private @SuppressWarnings({"null", "NullAway.Init"}) EditText searchInput;
    private @SuppressWarnings({"null", "NullAway.Init"}) ImageButton searchButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView accountsList;
    private @SuppressWarnings({"null", "NullAway.Init"}) View groupsScroll;
    private @SuppressWarnings({"null", "NullAway.Init"}) LinearLayout groupsList;
    private @SuppressWarnings({"null", "NullAway.Init"}) View emptyPage;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView emptyTitle;
    private @SuppressWarnings({"null", "NullAway.Init"}) TextView emptyDescription;
    private @SuppressWarnings({"null", "NullAway.Init"}) AccountsAdapter accountsAdapter;
    private @SuppressWarnings({"null", "NullAway.Init"}) OnBackPressedCallback closeSearchCallback;

    // The selected group, null shows all accounts
    private @Nullable String groupId;
    private int oldLanguage = -1;
    private int oldTheme = -1;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        vault = Vault.get(this);
        accountsList = findViewById(R.id.main_accounts_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), accountsList);

        // Search
        title = findViewById(R.id.main_title);
        searchInput = findViewById(R.id.main_search_input);
        searchButton = findViewById(R.id.main_search_button);
        searchButton.setOnClickListener(view -> setSearchOpen(searchInput.getVisibility() != View.VISIBLE));
        searchInput.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                updateAccounts();
            }
        });
        closeSearchCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                setSearchOpen(false);
            }
        };
        getOnBackPressedDispatcher().addCallback(this, closeSearchCallback);

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Pull to sync
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnRefreshListener(this::sync);

        // Add button above the navigation bar
        addButton = findViewById(R.id.main_add_button);
        var addButtonMargin = ((ViewGroup.MarginLayoutParams)addButton.getLayoutParams()).bottomMargin;
        ViewCompat.setOnApplyWindowInsetsListener(addButton, (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars());
            ((ViewGroup.MarginLayoutParams)view.getLayoutParams()).bottomMargin = addButtonMargin + insets.bottom;
            view.requestLayout();
            return windowInsets;
        });
        addButton.setOnClickListener(view -> openAddDialog());

        // Groups and accounts
        groupsScroll = findViewById(R.id.main_groups_scroll);
        groupsList = findViewById(R.id.main_groups);
        emptyPage = findViewById(R.id.main_empty_page);
        emptyTitle = findViewById(R.id.main_empty_title);
        emptyDescription = findViewById(R.id.main_empty_description);
        accountsAdapter = new AccountsAdapter(this::copyCode, this::openAccountMenu, this::generateHotpCode);
        accountsList.setItemAnimator(null);
        accountsList.setAdapter(accountsAdapter);
        vault.addListener(onVaultChange);
        updateAccounts();

        // Show update alert
        UpdateAlert.checkAndShow(this, addButton,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/plaat2fa/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/plaat2fa-android/v%s");
    }

    @Override
    public void onDestroy() {
        super.onDestroy();
        vault.removeListener(onVaultChange);
    }

    @Override
    public void onResume() {
        super.onResume();
        handler.post(tick);
        Sync.run(this, null);
    }

    @Override
    public void onPause() {
        super.onPause();
        handler.removeCallbacks(tick);
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_groups) {
            startActivity(new Intent(this, GroupsActivity.class));
            return true;
        }
        if (item.getItemId() == R.id.menu_options_settings) {
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    private void onSettingsClosed() {
        // The activity can be recreated while the settings are open
        if (oldTheme == -1)
            return;
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        if (languageChanged || oldTheme != settings.getTheme())
            handler.post(() -> recreate());
        oldLanguage = oldTheme = -1;
    }

    private void sync() {
        Sync.run(this, errorMessage -> {
            swipeRefresh.setRefreshing(false);
            if (errorMessage != null)
                Snackbar.make(swipeRefresh, errorMessage, Snackbar.LENGTH_LONG).setAnchorView(addButton).show();
        });
    }

    private void openAddDialog() {
        var items = new String[] {getString(R.string.main_add_scan), getString(R.string.main_add_manual)};
        new AlertDialog.Builder(this)
            .setTitle(R.string.main_add_button)
            .setItems(items,
                (dialog, which) -> {
                    if (which == 0) {
                        scanLauncher.launch(new Intent(this, ScanActivity.class));
                    } else {
                        var intent = new Intent(this, AccountActivity.class);
                        if (groupId != null)
                            intent.putExtra(AccountActivity.EXTRA_GROUP_ID, groupId);
                        startActivity(intent);
                    }
                })
            .show();
    }

    private void setSearchOpen(boolean open) {
        title.setVisibility(open ? View.GONE : View.VISIBLE);
        searchInput.setVisibility(open ? View.VISIBLE : View.GONE);
        searchButton.setImageResource(open ? R.drawable.ic_close : R.drawable.ic_magnify);
        searchButton.setContentDescription(
            getString(open ? R.string.main_search_clear_button : R.string.main_search_button));
        closeSearchCallback.setEnabled(open);
        var inputMethodManager = getSystemService(InputMethodManager.class);
        if (open) {
            searchInput.requestFocus();
            inputMethodManager.showSoftInput(searchInput, 0);
        } else {
            searchInput.setText("");
            inputMethodManager.hideSoftInputFromWindow(searchInput.getWindowToken(), 0);
        }
    }

    private void updateGroups() {
        var groups = vault.getGroups();
        if (groupId != null && vault.findGroup(groupId) == null)
            groupId = null;
        groupsScroll.setVisibility(groups.isEmpty() ? View.GONE : View.VISIBLE);
        groupsList.removeAllViews();
        addGroupChip(getString(R.string.main_all_groups_chip), null);
        for (var group : groups)
            addGroupChip(group.name, group.id);
    }

    private void addGroupChip(String name, @Nullable String id) {
        var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, groupsList, false);
        chip.setText(name);
        // A selected filter chip shows a check mark with less padding before it
        if (id == null ? groupId == null : id.equals(groupId)) {
            chip.setSelected(true);
            chip.setCompoundDrawablesRelativeWithIntrinsicBounds(R.drawable.ic_chip_check, 0, 0, 0);
            chip.setPaddingRelative((int)(8 * getResources().getDisplayMetrics().density), 0, chip.getPaddingEnd(), 0);
        }
        chip.setOnClickListener(view -> {
            groupId = id;
            updateAccounts(() -> accountsList.scrollToPosition(0));
        });
        groupsList.addView(chip);
    }

    private void updateAccounts() {
        updateAccounts(null);
    }

    /// Show the accounts of the selected group that match the search query, onShown runs once they are in the list
    private void updateAccounts(@Nullable Runnable onShown) {
        updateGroups();
        swipeRefresh.setEnabled(vault.isConnected());
        var query = searchInput.getText().toString().trim();
        var accounts = vault.getAccounts()
                           .stream()
                           .filter(account -> groupId == null || groupId.equals(account.groupId))
                           .filter(account -> query.isEmpty() || account.matches(query))
                           .toList();
        accountsAdapter.submitList(accounts, onShown);
        var isFiltered = !query.isEmpty() || groupId != null;
        emptyPage.setVisibility(accounts.isEmpty() ? View.VISIBLE : View.GONE);
        emptyTitle.setText(isFiltered ? R.string.main_empty_search_title_label : R.string.main_empty_title_label);
        emptyDescription.setText(
            isFiltered ? R.string.main_empty_search_description_label : R.string.main_empty_description_label);
    }

    private void openAccountMenu(View view, Account account) {
        var menu = new PopupMenu(this, view, Gravity.END);
        menu.getMenuInflater().inflate(R.menu.account, menu.getMenu());
        menu.setOnMenuItemClickListener(item -> {
            if (item.getItemId() == R.id.menu_account_edit) {
                startActivity(new Intent(this, AccountActivity.class).putExtra(AccountActivity.EXTRA_ID, account.id));
                return true;
            }
            vault.moveAccount(account, item.getItemId() == R.id.menu_account_move_up ? -1 : 1);
            Sync.run(this, null);
            return true;
        });
        menu.show();
    }

    private void copyCode(Account account) {
        var code = accountsAdapter.getCode(account);
        if (code == null) {
            if (account.isHotp())
                generateHotpCode(account);
            return;
        }
        var clip = ClipData.newPlainText(account.service, code);
        // Keep the code out of the clipboard preview and history
        var extras = new PersistableBundle();
        extras.putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true);
        clip.getDescription().setExtras(extras);
        getSystemService(ClipboardManager.class).setPrimaryClip(clip);
        // Android 13 and higher show their own copied message
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU)
            Snackbar.make(swipeRefresh, R.string.main_copied_message, Snackbar.LENGTH_SHORT)
                .setAnchorView(addButton)
                .show();
    }

    // A HOTP code uses up the counter, the next code needs the next counter value
    private void generateHotpCode(Account account) {
        var updated = account.copy();
        accountsAdapter.setHotpCode(updated, Native.code(updated, 0));
        updated.counter++;
        vault.saveAccount(updated);
        Sync.run(this, null);
    }
}

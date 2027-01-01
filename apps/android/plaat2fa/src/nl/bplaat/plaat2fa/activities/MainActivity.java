/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;
import java.util.Objects;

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
import nl.plaatsoft.android.signals.Computed;
import nl.plaatsoft.android.signals.Signal;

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
    private final Signal<Boolean> searchOpen = signal(false);
    private final Signal<String> query = signal("");
    // The selected group, null shows all accounts
    private final Signal<@Nullable String> groupId = signal(null);

    private @SuppressWarnings({"null", "NullAway.Init"}) Vault vault;
    private final Computed<List<Account>> accounts = computed(() -> {
        vault.version();
        var group = groupId.get();
        var search = query.get().trim();
        return vault.getAccounts()
            .stream()
            .filter(account -> group == null || group.equals(account.groupId))
            .filter(account -> search.isEmpty() || account.matches(search))
            .toList();
    });
    private @SuppressWarnings({"null", "NullAway.Init"}) SwipeRefreshLayout swipeRefresh;
    private @SuppressWarnings({"null", "NullAway.Init"}) View addButton;
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView accountsList;
    private @SuppressWarnings({"null", "NullAway.Init"}) AccountsAdapter accountsAdapter;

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
        EditText searchInput = findViewById(R.id.main_search_input);
        ImageButton searchButton = findViewById(R.id.main_search_button);
        searchButton.setOnClickListener(view -> searchOpen.set(!searchOpen.get()));
        var closeSearchCallback = new OnBackPressedCallback(false) {
            @Override
            public void handleOnBackPressed() {
                searchOpen.set(false);
            }
        };
        getOnBackPressedDispatcher().addCallback(this, closeSearchCallback);
        visible(findViewById(R.id.main_title), () -> !searchOpen.get());
        visible(searchInput, searchOpen);
        input(searchInput, query);
        bind(searchButton, ImageButton::setImageResource,
            () -> searchOpen.get() ? R.drawable.ic_close : R.drawable.ic_magnify);
        bind(searchButton, View::setContentDescription,
            () -> getString(searchOpen.get() ? R.string.main_search_clear_button : R.string.main_search_button));
        effect(() -> closeSearchCallback.setEnabled(searchOpen.get()));
        effect(() -> {
            var inputMethodManager = getSystemService(InputMethodManager.class);
            if (searchOpen.get()) {
                searchInput.requestFocus();
                inputMethodManager.showSoftInput(searchInput, 0);
            } else {
                query.set("");
                inputMethodManager.hideSoftInputFromWindow(searchInput.getWindowToken(), 0);
            }
        });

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
        accountsAdapter = new AccountsAdapter(this::copyCode, this::openAccountMenu, this::generateHotpCode);
        accountsList.setItemAnimator(null);
        accountsList.setAdapter(accountsAdapter);
        scope.run(this::bindAccounts);

        // Show update alert
        UpdateAlert.checkAndShow(this, addButton,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/plaat2fa/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/plaat2fa-android/v%s");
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
                        var group = groupId.get();
                        if (group != null)
                            intent.putExtra(AccountActivity.EXTRA_GROUP_ID, group);
                        startActivity(intent);
                    }
                })
            .show();
    }

    /// Shows the groups and the accounts of the selected group that match the search query
    private void bindAccounts() {
        var groups = computed(() -> {
            vault.version();
            return vault.getGroups();
        });
        effect(() -> {
            var group = groupId.get();
            if (group != null && groups.get().stream().noneMatch(other -> other.id.equals(group)))
                groupId.set(null);
        });
        visible(findViewById(R.id.main_groups_scroll), () -> !groups.get().isEmpty());
        LinearLayout groupsList = findViewById(R.id.main_groups);
        effect(() -> {
            groupsList.removeAllViews();
            addGroupChip(groupsList, getString(R.string.main_all_groups_chip), null);
            for (var group : groups.get())
                addGroupChip(groupsList, group.name, group.id);
        });

        bind(swipeRefresh, SwipeRefreshLayout::setEnabled, () -> {
            vault.version();
            return vault.isConnected();
        });
        effect(() -> accountsAdapter.submit(accounts.get()));
        var isFiltered = computed(() -> !query.get().trim().isEmpty() || groupId.get() != null);
        visible(findViewById(R.id.main_empty_page), () -> accounts.get().isEmpty());
        text(findViewById(R.id.main_empty_title),
            () -> getText(isFiltered.get() ? R.string.main_empty_search_title_label : R.string.main_empty_title_label));
        text(findViewById(R.id.main_empty_description),
            ()
                -> getText(isFiltered.get() ? R.string.main_empty_search_description_label
                                            : R.string.main_empty_description_label));
    }

    private void addGroupChip(LinearLayout groupsList, String name, @Nullable String id) {
        var chip = (TextView)LayoutInflater.from(this).inflate(R.layout.item_chip, groupsList, false);
        chip.setText(name);
        // A selected filter chip shows a check mark with less padding before it
        var padding = chip.getPaddingStart();
        bind(chip, (view, selected) -> {
            view.setSelected(selected);
            view.setCompoundDrawablesRelativeWithIntrinsicBounds(selected ? R.drawable.ic_chip_check : 0, 0, 0, 0);
            view.setPaddingRelative(
                selected ? (int)(8 * getResources().getDisplayMetrics().density) : padding, 0, view.getPaddingEnd(), 0);
        }, () -> Objects.equals(groupId.get(), id));
        chip.setOnClickListener(view -> {
            groupId.set(id);
            // Submitting the same list again runs the callback once it is shown
            accountsAdapter.submit(accounts.get(), () -> accountsList.scrollToPosition(0));
        });
        groupsList.addView(chip);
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

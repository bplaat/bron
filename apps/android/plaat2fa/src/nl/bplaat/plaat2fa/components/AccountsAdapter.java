/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.HashMap;
import java.util.Map;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.TextView;

import nl.bplaat.plaat2fa.Native;
import nl.bplaat.plaat2fa.R;
import nl.bplaat.plaat2fa.models.Account;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

public class AccountsAdapter extends ItemAdapter<Account> {
    /// The icon of an account, decoded again only when it changes
    private static record Icon(String service, @Nullable String icon) {}

    // The current time in seconds, the codes and countdown colors follow it
    private final Signal<Long> now = signal(nowSeconds());
    // HOTP codes are only shown after generating them, which uses up the counter
    private final Signal<Map<String, String>> hotpCodes = signal(Map.of());

    private final Consumer<Account> onAccountClick;
    private final BiConsumer<View, Account> onAccountLongClick;
    private final Consumer<Account> onGenerateClick;

    public AccountsAdapter(Consumer<Account> onAccountClick, BiConsumer<View, Account> onAccountLongClick,
        Consumer<Account> onGenerateClick) {
        super(account -> account.id);
        this.onAccountClick = onAccountClick;
        this.onAccountLongClick = onAccountLongClick;
        this.onGenerateClick = onGenerateClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Account> account) {
        var context = parent.getContext();
        var view = LayoutInflater.from(context).inflate(R.layout.item_account, parent, false);
        TextView letter = view.findViewById(R.id.account_letter);
        bind(view.<ImageView>findViewById(R.id.account_icon),
            (iconView, icon)
                -> AccountIcon.bind(letter, iconView, icon.service(), icon.icon()),
            () -> new Icon(account.get().service, account.get().icon));
        text(view.findViewById(R.id.account_service), () -> account.get().service);
        TextView name = view.findViewById(R.id.account_name);
        text(name, () -> account.get().account);
        visible(name, () -> !account.get().account.isEmpty());
        CountdownView countdown = view.findViewById(R.id.account_countdown);
        visible(countdown, () -> !account.get().isHotp());
        bind(countdown, CountdownView::setPeriod, () -> account.get().period);
        ImageButton generateButton = view.findViewById(R.id.account_generate_button);
        visible(generateButton, () -> account.get().isHotp());
        bind(generateButton, ImageButton::setContentDescription,
            () -> context.getString(R.string.main_generate_button, account.get().service));
        generateButton.setOnClickListener(v -> onGenerateClick.accept(account.peek()));
        view.setOnClickListener(v -> onAccountClick.accept(account.peek()));
        view.setOnLongClickListener(v -> {
            onAccountLongClick.accept(v, account.peek());
            return true;
        });

        TextView code = view.findViewById(R.id.account_code);
        text(code, () -> {
            var value = codeOf(account.get(), hotpCodes.get(), now.get());
            return formatCode(value != null ? value : "•".repeat(account.get().digits));
        });
        bind(code, TextView::setTextColor, () -> {
            var period = Math.max(1, account.get().period);
            var warning = !account.get().isHotp() && period - now.get() % period <= CountdownView.WARNING_SECONDS;
            return context.getColor(warning ? R.color.warning_color : R.color.code_color);
        });
        return view;
    }

    private static long nowSeconds() {
        return System.currentTimeMillis() / 1000;
    }

    // Every change of an account changes its update time
    @Override
    protected boolean areContentsTheSame(Account oldAccount, Account newAccount) {
        return oldAccount.updatedAt.equals(newAccount.updatedAt);
    }

    public void tick() {
        now.set(nowSeconds());
    }

    public void setHotpCode(Account account, String code) {
        var codes = new HashMap<>(hotpCodes.peek());
        codes.put(account.id, code);
        hotpCodes.set(codes);
    }

    // The code shown for an account, null for HOTP accounts that have no code yet or invalid accounts
    public @Nullable String getCode(Account account) {
        return codeOf(account, hotpCodes.peek(), nowSeconds());
    }

    private static @Nullable String codeOf(Account account, Map<String, String> hotpCodes, long time) {
        if (account.isHotp())
            return hotpCodes.get(account.id);
        try {
            return Native.code(account, time);
        } catch (RuntimeException exception) {
            return null;
        }
    }

    // Split codes in two halves for readability
    private static String formatCode(String code) {
        if (code.length() < 6)
            return code;
        var half = (code.length() + 1) / 2;
        return code.substring(0, half) + " " + code.substring(half);
    }
}

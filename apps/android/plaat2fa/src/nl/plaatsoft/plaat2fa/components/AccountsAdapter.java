/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.components;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.DiffUtil;
import androidx.recyclerview.widget.ListAdapter;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.plaat2fa.Native;
import nl.plaatsoft.plaat2fa.R;
import nl.plaatsoft.plaat2fa.models.Account;

import org.jspecify.annotations.Nullable;

public class AccountsAdapter extends ListAdapter<Account, AccountsAdapter.ViewHolder> {
    // Rebinds only the codes and countdowns every second
    private static final Object PAYLOAD_TICK = new Object();

    private static final DiffUtil.ItemCallback<Account> DIFF_CALLBACK = new DiffUtil.ItemCallback<>() {
        @Override
        public boolean areItemsTheSame(Account oldAccount, Account newAccount) {
            return oldAccount.id.equals(newAccount.id);
        }

        // Every change of an account changes its update time
        @Override
        public boolean areContentsTheSame(Account oldAccount, Account newAccount) {
            return oldAccount.updatedAt.equals(newAccount.updatedAt);
        }
    };

    public static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView letter;
        private final ImageView icon;
        private final TextView service;
        private final TextView code;
        private final TextView name;
        private final CountdownView countdown;
        private final ImageButton generateButton;

        ViewHolder(View view) {
            super(view);
            letter = view.findViewById(R.id.account_letter);
            icon = view.findViewById(R.id.account_icon);
            service = view.findViewById(R.id.account_service);
            code = view.findViewById(R.id.account_code);
            name = view.findViewById(R.id.account_name);
            countdown = view.findViewById(R.id.account_countdown);
            generateButton = view.findViewById(R.id.account_generate_button);
        }
    }

    private final Consumer<Account> onAccountClick;
    private final BiConsumer<View, Account> onAccountLongClick;
    private final Consumer<Account> onGenerateClick;
    // HOTP codes are only shown after generating them, which uses up the counter
    private final Map<String, String> hotpCodes = new HashMap<>();

    public AccountsAdapter(Consumer<Account> onAccountClick, BiConsumer<View, Account> onAccountLongClick,
        Consumer<Account> onGenerateClick) {
        super(DIFF_CALLBACK);
        this.onAccountClick = onAccountClick;
        this.onAccountLongClick = onAccountLongClick;
        this.onGenerateClick = onGenerateClick;
    }

    public void tick() {
        notifyItemRangeChanged(0, getItemCount(), PAYLOAD_TICK);
    }

    public void setHotpCode(Account account, String code) {
        hotpCodes.put(account.id, code);
    }

    // The code shown for an account, null for HOTP accounts that have no code yet or invalid accounts
    public @Nullable String getCode(Account account) {
        if (account.isHotp())
            return hotpCodes.get(account.id);
        try {
            return Native.code(account, System.currentTimeMillis() / 1000);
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

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_account, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position, List<Object> payloads) {
        if (payloads.contains(PAYLOAD_TICK))
            bindCode(holder, getItem(position));
        else
            super.onBindViewHolder(holder, position, payloads);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var account = getItem(position);
        var context = holder.itemView.getContext();

        AccountIcon.bind(holder.letter, holder.icon, account.service, account.icon);
        holder.service.setText(account.service);
        holder.name.setText(account.account);
        holder.name.setVisibility(account.account.isEmpty() ? View.GONE : View.VISIBLE);
        holder.countdown.setVisibility(account.isHotp() ? View.GONE : View.VISIBLE);
        holder.countdown.setPeriod(account.period);
        holder.generateButton.setVisibility(account.isHotp() ? View.VISIBLE : View.GONE);
        holder.generateButton.setContentDescription(context.getString(R.string.main_generate_button, account.service));
        holder.generateButton.setOnClickListener(view -> onGenerateClick.accept(account));
        holder.itemView.setOnClickListener(view -> onAccountClick.accept(account));
        holder.itemView.setOnLongClickListener(view -> {
            onAccountLongClick.accept(view, account);
            return true;
        });
        bindCode(holder, account);
    }

    private void bindCode(ViewHolder holder, Account account) {
        var code = getCode(account);
        holder.code.setText(formatCode(code != null ? code : "•".repeat(account.digits)));
        if (!account.isHotp()) {
            var period = Math.max(1, account.period);
            var remaining = period - (System.currentTimeMillis() / 1000) % period;
            var warning = remaining <= CountdownView.WARNING_SECONDS;
            holder.code.setTextColor(
                holder.itemView.getContext().getColor(warning ? R.color.warning_color : R.color.code_color));
        }
    }
}

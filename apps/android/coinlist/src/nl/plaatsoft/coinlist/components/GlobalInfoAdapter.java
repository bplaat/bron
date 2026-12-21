/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.coinlist.components;

import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.coinlist.Formatters;
import nl.plaatsoft.coinlist.R;
import nl.plaatsoft.coinlist.Settings;
import nl.plaatsoft.coinlist.models.GlobalData;

import org.jspecify.annotations.Nullable;

public class GlobalInfoAdapter extends RecyclerView.Adapter<GlobalInfoAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final View content;
        private final TextView marketCap;
        private final TextView volume;
        private final TextView dominance;

        ViewHolder(View view) {
            super(view);
            content = view.findViewById(R.id.global_info);
            marketCap = view.findViewById(R.id.global_info_market_cap);
            volume = view.findViewById(R.id.global_info_volume);
            dominance = view.findViewById(R.id.global_info_dominance);
        }
    }

    private final Settings settings;
    private final Runnable onClick;
    private @Nullable GlobalData data;

    public GlobalInfoAdapter(Settings settings, Runnable onClick) {
        this.settings = settings;
        this.onClick = onClick;
    }

    public void setData(@Nullable GlobalData data) {
        this.data = data;
        notifyItemChanged(0);
    }

    @Override
    public int getItemCount() {
        return 1;
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(
            LayoutInflater.from(parent.getContext()).inflate(R.layout.item_global_info, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        holder.content.setOnClickListener(view -> onClick.run());

        var background = data == null ? R.drawable.placeholder_background : 0;
        holder.marketCap.setBackgroundResource(background);
        holder.volume.setBackgroundResource(background);
        holder.dominance.setBackgroundResource(background);
        if (data == null) {
            holder.marketCap.setText(null);
            holder.volume.setText(null);
            holder.dominance.setText(null);
            return;
        }

        var context = holder.itemView.getContext();
        var marketCap = new SpannableStringBuilder(
            context.getString(R.string.main_global_market_cap, Formatters.money(settings, data.marketCap())));
        marketCap.append(" ");
        marketCap.append(Formatters.changePercent(data.marketCapChange()),
            new ForegroundColorSpan(context.getColor(Formatters.changeColor(data.marketCapChange()))),
            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        holder.marketCap.setText(marketCap);
        holder.volume.setText(
            context.getString(R.string.main_global_volume, Formatters.money(settings, data.volume())));
        holder.dominance.setText(context.getString(R.string.main_global_dominance,
            Formatters.percent(data.bitcoinDominance()), Formatters.percent(data.ethereumDominance())));
    }
}

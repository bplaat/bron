/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.coinlist.components;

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

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.coinlist.Formatters;
import nl.plaatsoft.coinlist.R;
import nl.plaatsoft.coinlist.Settings;
import nl.plaatsoft.coinlist.models.Coin;

public class CoinsAdapter extends ListAdapter<Coin, RecyclerView.ViewHolder> {
    private static final DiffUtil.ItemCallback<Coin> DIFF_CALLBACK = new DiffUtil.ItemCallback<>() {
        @Override
        public boolean areItemsTheSame(Coin oldCoin, Coin newCoin) {
            return oldCoin.id().equals(newCoin.id());
        }

        @Override
        public boolean areContentsTheSame(Coin oldCoin, Coin newCoin) {
            return oldCoin.equals(newCoin);
        }
    };

    private static class PlaceholderViewHolder extends RecyclerView.ViewHolder {
        PlaceholderViewHolder(View view) {
            super(view);
        }
    }

    private static class CoinViewHolder extends RecyclerView.ViewHolder {
        private final View content;
        private final ImageView icon;
        private final TextView name;
        private final TextView price;
        private final TextView rank;
        private final TextView change;
        private final TextView stat;
        private final ImageButton starButton;

        CoinViewHolder(View view) {
            super(view);
            content = view.findViewById(R.id.coin_item);
            icon = view.findViewById(R.id.coin_icon);
            name = view.findViewById(R.id.coin_name);
            price = view.findViewById(R.id.coin_price);
            rank = view.findViewById(R.id.coin_rank);
            change = view.findViewById(R.id.coin_change);
            stat = view.findViewById(R.id.coin_stat);
            starButton = view.findViewById(R.id.coin_star_button);
        }
    }

    private final Settings settings;
    private final Consumer<Coin> onCoinClick;
    private final Consumer<Coin> onStarClick;

    public CoinsAdapter(Settings settings, Consumer<Coin> onCoinClick, Consumer<Coin> onStarClick) {
        super(DIFF_CALLBACK);
        this.settings = settings;
        this.onCoinClick = onCoinClick;
        this.onStarClick = onStarClick;
    }

    @Override
    public int getItemViewType(int position) {
        return getItem(position).isPlaceholder() ? R.layout.item_coin_placeholder : R.layout.item_coin;
    }

    @Override
    public RecyclerView.ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var view = LayoutInflater.from(parent.getContext()).inflate(viewType, parent, false);
        return viewType == R.layout.item_coin ? new CoinViewHolder(view) : new PlaceholderViewHolder(view);
    }

    @Override
    public void onBindViewHolder(RecyclerView.ViewHolder holder, int position) {
        if (holder instanceof CoinViewHolder coinHolder)
            bindCoin(coinHolder, getItem(position));
    }

    private void bindCoin(CoinViewHolder holder, Coin coin) {
        var context = holder.itemView.getContext();
        FetchImageTask.with(context)
            .load(coin.imageUrl())
            .width(holder.icon.getLayoutParams().width)
            .transparent()
            .fadeIn()
            .into(holder.icon)
            .fetch();
        holder.name.setText(coin.name());
        holder.price.setText(Formatters.money(settings, coin.price()));
        holder.rank.setText("#" + coin.rank());
        holder.change.setText(Formatters.changePercent(coin.priceChange()));
        holder.change.setTextColor(context.getColor(Formatters.changeColor(coin.priceChange())));
        holder.stat.setText(switch (coin.visibleStat()) {
            case Coin.VISIBLE_STAT_VOLUME ->
                context.getString(R.string.main_extra_volume, Formatters.money(settings, coin.volume()));
            case Coin.VISIBLE_STAT_SUPPLY ->
                context.getString(R.string.main_extra_supply, Formatters.number(settings, coin.supply()));
            default -> context.getString(R.string.main_extra_market_cap, Formatters.money(settings, coin.marketCap()));
        });
        holder.starButton.setSelected(coin.starred());
        holder.starButton.setContentDescription(context.getString(R.string.main_star_button, coin.name()));
        holder.starButton.setOnClickListener(view -> onStarClick.accept(coin));
        holder.content.setOnClickListener(view -> onCoinClick.accept(coin));
    }
}

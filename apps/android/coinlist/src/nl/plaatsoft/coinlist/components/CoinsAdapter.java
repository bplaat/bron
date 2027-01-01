/*
 * Copyright (c) 2021-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.coinlist.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;

import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.TextView;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.coinlist.Formatters;
import nl.plaatsoft.coinlist.R;
import nl.plaatsoft.coinlist.Settings;
import nl.plaatsoft.coinlist.models.Coin;

public class CoinsAdapter extends ItemAdapter<Coin> {
    private final Settings settings;
    private final Consumer<Coin> onCoinClick;
    private final Consumer<Coin> onStarClick;

    public CoinsAdapter(Settings settings, Consumer<Coin> onCoinClick, Consumer<Coin> onStarClick) {
        super(Coin::id);
        this.settings = settings;
        this.onCoinClick = onCoinClick;
        this.onStarClick = onStarClick;
    }

    @Override
    protected int viewType(Coin coin) {
        return coin.isPlaceholder() ? 1 : 0;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Coin> coin) {
        var context = parent.getContext();
        var inflater = LayoutInflater.from(context);
        if (coin.peek().isPlaceholder())
            return inflater.inflate(R.layout.item_coin_placeholder, parent, false);

        var view = inflater.inflate(R.layout.item_coin, parent, false);
        bind(view.<ImageView>findViewById(R.id.coin_icon),
            (icon, imageUrl)
                -> FetchImageTask.with(context)
                    .load(imageUrl)
                    .width(icon.getLayoutParams().width)
                    .transparent()
                    .fadeIn()
                    .into(icon)
                    .fetch(),
            () -> coin.get().imageUrl());
        text(view.findViewById(R.id.coin_name), () -> coin.get().name());
        text(view.findViewById(R.id.coin_price), () -> Formatters.money(settings, coin.get().price()));
        text(view.findViewById(R.id.coin_rank), () -> "#" + coin.get().rank());
        TextView change = view.findViewById(R.id.coin_change);
        text(change, () -> Formatters.changePercent(coin.get().priceChange()));
        bind(change, TextView::setTextColor, () -> context.getColor(Formatters.changeColor(coin.get().priceChange())));
        text(view.findViewById(R.id.coin_stat), () -> {
            var c = coin.get();
            return switch (c.visibleStat()) {
                case Coin.VISIBLE_STAT_VOLUME ->
                    context.getString(R.string.main_extra_volume, Formatters.money(settings, c.volume()));
                case Coin.VISIBLE_STAT_SUPPLY ->
                    context.getString(R.string.main_extra_supply, Formatters.number(settings, c.supply()));
                default -> context.getString(R.string.main_extra_market_cap, Formatters.money(settings, c.marketCap()));
            };
        });
        ImageButton starButton = view.findViewById(R.id.coin_star_button);
        bind(starButton, ImageButton::setSelected, () -> coin.get().starred());
        bind(starButton, ImageButton::setContentDescription,
            () -> context.getString(R.string.main_star_button, coin.get().name()));
        starButton.setOnClickListener(v -> onStarClick.accept(coin.peek()));
        view.findViewById(R.id.coin_item).setOnClickListener(v -> onCoinClick.accept(coin.peek()));
        return view;
    }
}

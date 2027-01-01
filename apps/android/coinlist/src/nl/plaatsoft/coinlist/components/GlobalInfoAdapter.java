/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.coinlist.components;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.computed;

import java.util.List;

import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.coinlist.Formatters;
import nl.plaatsoft.coinlist.R;
import nl.plaatsoft.coinlist.Settings;
import nl.plaatsoft.coinlist.models.GlobalData;

import org.jspecify.annotations.Nullable;

/// One row with the global market info, a placeholder while it loads
public class GlobalInfoAdapter extends ItemAdapter<GlobalInfoAdapter.Info> {
    public static record Info(@Nullable GlobalData data) {}

    private final Settings settings;
    private final Runnable onClick;

    public GlobalInfoAdapter(Settings settings, Runnable onClick) {
        super(info -> 0);
        this.settings = settings;
        this.onClick = onClick;
        setData(null);
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Info> info) {
        var context = parent.getContext();
        var view = LayoutInflater.from(context).inflate(R.layout.item_global_info, parent, false);
        view.findViewById(R.id.global_info).setOnClickListener(v -> onClick.run());
        TextView marketCap = view.findViewById(R.id.global_info_market_cap);
        TextView volume = view.findViewById(R.id.global_info_volume);
        TextView dominance = view.findViewById(R.id.global_info_dominance);
        var loaded = computed(() -> info.get().data() != null);
        for (var label : List.of(marketCap, volume, dominance))
            bind(label, TextView::setBackgroundResource, () -> loaded.get() ? 0 : R.drawable.placeholder_background);
        text(marketCap, () -> {
            var data = info.get().data();
            if (data == null)
                return null;
            var text = new SpannableStringBuilder(
                context.getString(R.string.main_global_market_cap, Formatters.money(settings, data.marketCap())));
            text.append(" ");
            text.append(Formatters.changePercent(data.marketCapChange()),
                new ForegroundColorSpan(context.getColor(Formatters.changeColor(data.marketCapChange()))),
                Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            return text;
        });
        text(volume, () -> {
            var data = info.get().data();
            return data != null
                ? context.getString(R.string.main_global_volume, Formatters.money(settings, data.volume()))
                : null;
        });
        text(dominance, () -> {
            var data = info.get().data();
            return data != null
                ? context.getString(R.string.main_global_dominance, Formatters.percent(data.bitcoinDominance()),
                      Formatters.percent(data.ethereumDominance()))
                : null;
        });
        return view;
    }

    public void setData(@Nullable GlobalData data) {
        submit(List.of(new Info(data)));
    }
}

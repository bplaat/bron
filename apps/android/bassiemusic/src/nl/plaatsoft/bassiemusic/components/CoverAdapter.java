/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.List;
import java.util.function.Consumer;
import java.util.function.Function;

import android.net.Uri;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;
import nl.plaatsoft.bassiemusic.services.Covers;

/** The covers of albums or artists for a grid */
public class CoverAdapter<T> extends RecyclerView.Adapter<CoverAdapter.ViewHolder> {
    public static record Cover(Uri uri, String title, String subtitle) {}

    static class ViewHolder extends RecyclerView.ViewHolder {
        private final ImageView image;
        private final TextView title;
        private final TextView subtitle;

        ViewHolder(View view) {
            super(view);
            image = view.findViewById(R.id.cover_image);
            title = view.findViewById(R.id.cover_title);
            subtitle = view.findViewById(R.id.cover_subtitle);
        }
    }

    private final Function<T, Cover> toCover;
    private final Consumer<T> onItemClick;
    private List<T> items = List.of();

    public CoverAdapter(Function<T, Cover> toCover, Consumer<T> onItemClick) {
        this.toCover = toCover;
        this.onItemClick = onItemClick;
    }

    public void setItems(List<T> items) {
        this.items = items;
        notifyDataSetChanged();
    }

    public String getSectionLabel(int position) {
        return FastScroller.getSectionLabel(toCover.apply(items.get(position)).title());
    }

    @Override
    public int getItemCount() {
        return items.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_cover, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var item = items.get(position);
        var cover = toCover.apply(item);
        var context = holder.itemView.getContext();
        Covers.load(cover.uri(), holder.image, context.getResources().getDimensionPixelSize(R.dimen.cover_min_width));
        holder.title.setText(cover.title());
        holder.subtitle.setText(cover.subtitle());
        holder.itemView.setOnClickListener(view -> onItemClick.accept(item));
    }
}

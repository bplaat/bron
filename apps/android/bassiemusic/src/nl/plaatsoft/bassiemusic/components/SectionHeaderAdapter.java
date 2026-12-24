/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;

/** The title above a part of a list, with a button to show all of its items when there are more */
public class SectionHeaderAdapter extends RecyclerView.Adapter<SectionHeaderAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView title;
        private final View showAllButton;

        ViewHolder(View view) {
            super(view);
            title = view.findViewById(R.id.section_header_title);
            showAllButton = view.findViewById(R.id.section_header_show_all_button);
        }
    }

    private final int titleId;
    private final Runnable onShowAllClick;
    private boolean isVisible;
    private boolean hasMore;

    public SectionHeaderAdapter(int titleId, Runnable onShowAllClick) {
        this.titleId = titleId;
        this.onShowAllClick = onShowAllClick;
    }

    public void setState(boolean isVisible, boolean hasMore) {
        this.isVisible = isVisible;
        this.hasMore = hasMore;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return isVisible ? 1 : 0;
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(
            LayoutInflater.from(parent.getContext()).inflate(R.layout.item_section_header, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        holder.title.setText(titleId);
        holder.showAllButton.setVisibility(hasMore ? View.VISIBLE : View.GONE);
        holder.showAllButton.setOnClickListener(v -> onShowAllClick.run());
    }
}

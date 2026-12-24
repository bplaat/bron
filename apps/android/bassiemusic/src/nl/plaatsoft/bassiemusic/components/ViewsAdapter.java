/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.List;

import android.view.View;
import android.view.ViewGroup;
import androidx.recyclerview.widget.RecyclerView;

/** Shows views that already exist, as the pages of a pager or between the items of other adapters */
public class ViewsAdapter extends RecyclerView.Adapter<ViewsAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        ViewHolder(View view) {
            super(view);
        }
    }

    private final List<View> views;

    public ViewsAdapter(List<View> views) {
        this.views = views;
    }

    @Override
    public int getItemCount() {
        return views.size();
    }

    // Every view has its own type, so it is never used for another position
    @Override
    public int getItemViewType(int position) {
        return position;
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(views.get(viewType));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {}
}

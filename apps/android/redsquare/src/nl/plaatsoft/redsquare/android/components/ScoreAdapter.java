/*
 * Copyright (c) 2020-2024 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.redsquare.android.components;

import java.util.List;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.redsquare.android.R;
import nl.plaatsoft.redsquare.android.models.Score;

public class ScoreAdapter extends RecyclerView.Adapter<ScoreAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView name;
        private final TextView score;

        ViewHolder(View view) {
            super(view);
            name = view.findViewById(R.id.score_name);
            score = view.findViewById(R.id.score_score);
        }
    }

    private List<Score> scores = List.of();

    public void setScores(List<Score> scores) {
        this.scores = scores;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return scores.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_score, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var score = scores.get(position);
        holder.name.setText(score.name());
        holder.score.setText(String.valueOf(score.score()));
    }
}

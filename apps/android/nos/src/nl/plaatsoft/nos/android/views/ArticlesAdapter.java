/*
 * Copyright (c) 2019-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.views;

import java.util.List;
import java.util.function.Consumer;

import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.nos.android.R;
import nl.plaatsoft.nos.android.models.Article;

public class ArticlesAdapter extends RecyclerView.Adapter<ArticlesAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final ImageView image;
        private final TextView title;

        ViewHolder(View view) {
            super(view);
            image = view.findViewById(R.id.article_item_image);
            title = view.findViewById(R.id.article_item_title_label);
        }
    }

    private final Consumer<Article> onArticleClick;
    private List<Article> articles = List.of();

    public ArticlesAdapter(Consumer<Article> onArticleClick) {
        this.onArticleClick = onArticleClick;
        // Restore the scroll position once the articles are fetched
        setStateRestorationPolicy(StateRestorationPolicy.PREVENT_WHEN_EMPTY);
    }

    public void setArticles(List<Article> articles) {
        this.articles = articles;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return articles.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(R.layout.item_article, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var article = articles.get(position);
        var context = holder.itemView.getContext();
        FetchImageTask.with(context)
            .load(article.imageUrl())
            .fadeIn()
            .loadingColor(context.getColor(R.color.loading_color))
            .into(holder.image)
            .fetch();
        holder.title.setText(article.title());
        holder.itemView.setOnClickListener(view -> onArticleClick.accept(article));
    }
}

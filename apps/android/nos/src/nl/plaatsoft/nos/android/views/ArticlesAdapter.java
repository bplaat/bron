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
        private final TextView date;

        ViewHolder(View view) {
            super(view);
            image = view.findViewById(R.id.article_item_image);
            title = view.findViewById(R.id.article_item_title_label);
            date = view.findViewById(R.id.article_item_date_label);
        }
    }

    private final boolean hasFeatured;
    private final Consumer<Article> onArticleClick;
    private List<Article> articles = List.of();

    public ArticlesAdapter(boolean hasFeatured, Consumer<Article> onArticleClick) {
        this.hasFeatured = hasFeatured;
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
    public int getItemViewType(int position) {
        return hasFeatured && position == 0 ? R.layout.item_article_featured : R.layout.item_article;
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(LayoutInflater.from(parent.getContext()).inflate(viewType, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var article = articles.get(position);
        var context = holder.itemView.getContext();
        FetchImageTask.with(context)
            .load(article.imageUrl())
            .width(holder.image.getLayoutParams().width)
            .fadeIn()
            .loadingColor(context.getColor(R.color.loading_color))
            .into(holder.image)
            .fetch();
        holder.title.setText(article.title());
        holder.date.setText(article.relativeDate());
        holder.itemView.setOnClickListener(view -> onArticleClick.accept(article));
    }
}

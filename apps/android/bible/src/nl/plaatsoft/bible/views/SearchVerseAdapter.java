/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

import android.graphics.Typeface;
import android.text.Spannable;
import android.text.SpannableString;
import android.text.style.BackgroundColorSpan;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.models.SearchVerse;

public class SearchVerseAdapter extends RecyclerView.Adapter<SearchVerseAdapter.ViewHolder> {
    static class ViewHolder extends RecyclerView.ViewHolder {
        private final TextView contents;
        private final TextView bookChapter;

        ViewHolder(View view) {
            super(view);
            contents = view.findViewById(R.id.search_verse_contents);
            bookChapter = view.findViewById(R.id.search_verse_book_chapter);
        }
    }

    private final Typeface verseTypeface;
    private final Consumer<SearchVerse> onVerseClick;
    private String searchQuery = "";
    private List<SearchVerse> searchVerses = List.of();

    public SearchVerseAdapter(Typeface verseTypeface, Consumer<SearchVerse> onVerseClick) {
        this.verseTypeface = verseTypeface;
        this.onVerseClick = onVerseClick;
    }

    public void setSearchVerses(String searchQuery, List<SearchVerse> searchVerses) {
        this.searchQuery = searchQuery;
        this.searchVerses = searchVerses;
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return searchVerses.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        return new ViewHolder(
            LayoutInflater.from(parent.getContext()).inflate(R.layout.item_search_verse, parent, false));
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var searchVerse = searchVerses.get(position);
        var context = holder.itemView.getContext();

        var verseContents = searchVerse.verse().isSubtitle()
            ? searchVerse.verse().text()
            : searchVerse.verse().number() + " " + searchVerse.verse().text();
        var span = new SpannableString(verseContents);
        if (!searchVerse.verse().isSubtitle()) {
            span.setSpan(new ForegroundColorSpan(context.getColor(R.color.secondary_text_color)), 0,
                searchVerse.verse().number().length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            span.setSpan(new RelativeSizeSpan(0.75f), 0, searchVerse.verse().number().length(),
                Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        var highlightStart = verseContents.toLowerCase(Locale.ROOT).indexOf(searchQuery.toLowerCase(Locale.ROOT));
        span.setSpan(new BackgroundColorSpan(context.getColor(R.color.highlight_text_color)), highlightStart,
            highlightStart + searchQuery.length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);

        holder.contents.setTypeface(
            searchVerse.verse().isSubtitle() ? Typeface.create(verseTypeface, Typeface.BOLD) : verseTypeface);
        holder.contents.setLineSpacing(0, searchVerse.verse().isSubtitle() ? 1.0f : 1.2f);
        holder.contents.setText(span);

        holder.bookChapter.setText(searchVerse.book().name() + " " + searchVerse.chapter().number());
        holder.itemView.setOnClickListener(view -> onVerseClick.accept(searchVerse));
    }
}

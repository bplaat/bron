/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

import android.graphics.Typeface;
import android.view.ViewGroup;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bible.models.Bible;
import nl.plaatsoft.bible.models.Book;
import nl.plaatsoft.bible.models.Chapter;
import nl.plaatsoft.bible.services.BibleService;

public class ChapterPagesAdapter extends RecyclerView.Adapter<ChapterPagesAdapter.ViewHolder> {
    public static record Page(Book book, Chapter chapter) {}

    static class ViewHolder extends RecyclerView.ViewHolder {
        private final ChapterView chapterView;

        ViewHolder(ChapterView chapterView) {
            super(chapterView);
            this.chapterView = chapterView;
        }
    }

    private final BibleService bibleService = BibleService.getInstance();
    private String biblePath = "";
    private List<Page> pages = List.of();
    private Typeface typeface = Typeface.create(Typeface.SERIF, Typeface.NORMAL);
    private int bottomInset;
    private int pendingPosition = -1;
    private int pendingScrollY;
    private int pendingHighlightVerseId = -1;

    public void setBible(Bible bible) {
        if (bible.path().equals(biblePath))
            return;
        biblePath = bible.path();
        var pages = new ArrayList<Page>();
        for (var testament : bible.testaments()) {
            for (var book : testament.books()) {
                for (var chapter : book.chapters())
                    pages.add(new Page(book, chapter));
            }
        }
        this.pages = pages;
        notifyDataSetChanged();
    }

    public void setTypeface(Typeface typeface) {
        this.typeface = typeface;
        notifyDataSetChanged();
    }

    public void setBottomInset(int bottomInset) {
        if (this.bottomInset == bottomInset)
            return;
        this.bottomInset = bottomInset;
        notifyDataSetChanged();
    }

    public Page getPage(int position) {
        return pages.get(position);
    }

    public int indexOf(String bookKey, int chapterNumber) {
        for (var i = 0; i < pages.size(); i++) {
            var page = pages.get(i);
            if (page.book().key().equals(bookKey) && page.chapter().number() == chapterNumber)
                return i;
        }
        return -1;
    }

    // Show the page at this position scrolled to a position or highlighted verse when it is bound
    public void setPending(int position, int scrollY, int highlightVerseId) {
        pendingPosition = position;
        pendingScrollY = scrollY;
        pendingHighlightVerseId = highlightVerseId;
        notifyItemChanged(position);
    }

    @Override
    public int getItemCount() {
        return pages.size();
    }

    @Override
    public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var chapterView = new ChapterView(parent.getContext(), null);
        chapterView.setLayoutParams(new RecyclerView.LayoutParams(
            RecyclerView.LayoutParams.MATCH_PARENT, RecyclerView.LayoutParams.MATCH_PARENT));
        chapterView.setClipToPadding(false);
        return new ViewHolder(chapterView);
    }

    @Override
    public void onBindViewHolder(ViewHolder holder, int position) {
        var page = pages.get(position);
        var chapter = Objects.requireNonNull(bibleService.readChapter(
            holder.chapterView.getContext(), biblePath, page.book().key(), page.chapter().number()));
        holder.chapterView.setPaddingRelative(0, 0, 0, bottomInset);
        holder.chapterView.setTypeface(typeface);
        if (position == pendingPosition) {
            pendingPosition = -1;
            holder.chapterView.openChapter(chapter, pendingScrollY, pendingHighlightVerseId);
        } else {
            holder.chapterView.openChapter(chapter, 0, -1);
        }
    }
}

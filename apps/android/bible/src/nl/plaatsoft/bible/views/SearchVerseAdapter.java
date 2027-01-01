/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.views;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.signal;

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

import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.ReadSignal;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.models.SearchVerse;

public class SearchVerseAdapter extends ItemAdapter<SearchVerse> {
    private final Signal<String> searchQuery = signal("");

    private final Typeface verseTypeface;
    private final Consumer<SearchVerse> onVerseClick;

    public SearchVerseAdapter(Typeface verseTypeface, Consumer<SearchVerse> onVerseClick) {
        super(searchVerse -> searchVerse.verse().id());
        this.verseTypeface = verseTypeface;
        this.onVerseClick = onVerseClick;
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<SearchVerse> searchVerse) {
        var context = parent.getContext();
        var view = LayoutInflater.from(context).inflate(R.layout.item_search_verse, parent, false);
        TextView contents = view.findViewById(R.id.search_verse_contents);
        bind(contents, (target, isSubtitle) -> {
            target.setTypeface(isSubtitle ? Typeface.create(verseTypeface, Typeface.BOLD) : verseTypeface);
            target.setLineSpacing(0, isSubtitle ? 1.0f : 1.2f);
        }, () -> searchVerse.get().verse().isSubtitle());
        text(contents, () -> {
            var query = searchQuery.get();
            var verse = searchVerse.get().verse();
            var verseContents = verse.isSubtitle() ? verse.text() : verse.number() + " " + verse.text();
            var span = new SpannableString(verseContents);
            if (!verse.isSubtitle()) {
                span.setSpan(new ForegroundColorSpan(context.getColor(R.color.secondary_text_color)), 0,
                    verse.number().length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
                span.setSpan(
                    new RelativeSizeSpan(0.75f), 0, verse.number().length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            // The rows of the old results show the new query until the new results are shown
            var highlightStart = verseContents.toLowerCase(Locale.ROOT).indexOf(query.toLowerCase(Locale.ROOT));
            if (highlightStart != -1)
                span.setSpan(new BackgroundColorSpan(context.getColor(R.color.highlight_text_color)), highlightStart,
                    highlightStart + query.length(), Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            return span;
        });
        text(view.findViewById(R.id.search_verse_book_chapter),
            () -> searchVerse.get().book().name() + " " + searchVerse.get().chapter().number());
        view.setOnClickListener(v -> onVerseClick.accept(searchVerse.peek()));
        return view;
    }

    public void setSearchVerses(String searchQuery, List<SearchVerse> searchVerses) {
        batch(() -> {
            this.searchQuery.set(searchQuery);
            submit(searchVerses);
        });
    }
}

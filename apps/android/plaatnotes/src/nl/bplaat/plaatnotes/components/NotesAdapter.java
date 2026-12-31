/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaatnotes.components;

import java.util.ArrayList;
import java.util.List;

import android.graphics.Paint;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.recyclerview.widget.RecyclerView;
import androidx.recyclerview.widget.StaggeredGridLayoutManager;

import nl.bplaat.plaatnotes.Checklist;
import nl.bplaat.plaatnotes.R;
import nl.bplaat.plaatnotes.models.Note;

// Note cards in a staggered grid, with full width section headers between them
public class NotesAdapter extends RecyclerView.Adapter<RecyclerView.ViewHolder> {
    public static interface Listener {
        void onOpen(Note note);

        void onMenu(View view, Note note);

        void onToggleItem(Note note, int lineIndex);
    }

    private static final int TYPE_HEADER = 0;
    private static final int TYPE_NOTE = 1;
    private static final int MAX_LINES = 10;

    private final Listener listener;
    private final List<Object> items = new ArrayList<>();

    public NotesAdapter(Listener listener) {
        this.listener = listener;
    }

    // Items are header text or notes
    public void setItems(List<Object> newItems) {
        items.clear();
        items.addAll(newItems);
        notifyDataSetChanged();
    }

    @Override
    public int getItemCount() {
        return items.size();
    }

    @Override
    public int getItemViewType(int position) {
        return items.get(position) instanceof Note ? TYPE_NOTE : TYPE_HEADER;
    }

    @Override
    public RecyclerView.ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
        var inflater = LayoutInflater.from(parent.getContext());
        if (viewType == TYPE_HEADER) {
            var view = inflater.inflate(R.layout.item_header, parent, false);
            var layoutParams = (StaggeredGridLayoutManager.LayoutParams)view.getLayoutParams();
            layoutParams.setFullSpan(true);
            return new RecyclerView.ViewHolder(view) {};
        }
        return new NoteViewHolder(inflater.inflate(R.layout.item_note, parent, false));
    }

    @Override
    public void onBindViewHolder(RecyclerView.ViewHolder holder, int position) {
        var item = items.get(position);
        if (item instanceof Note note) {
            ((NoteViewHolder)holder).bind(note);
        } else {
            ((TextView)holder.itemView).setText((String)item);
        }
    }

    private class NoteViewHolder extends RecyclerView.ViewHolder {
        private final TextView titleLabel;
        private final LinearLayout lines;

        NoteViewHolder(View itemView) {
            super(itemView);
            titleLabel = itemView.findViewById(R.id.note_title_label);
            lines = itemView.findViewById(R.id.note_lines);
        }

        void bind(Note note) {
            var context = itemView.getContext();
            itemView.setBackground(NoteColors.createBackground(context, note.color, 12));
            itemView.setOnClickListener(view -> listener.onOpen(note));
            itemView.setOnLongClickListener(view -> {
                listener.onMenu(view, note);
                return true;
            });

            // A note without title shows its first heading as title, like the web app
            var bodyLines = note.body.split("\n", -1);
            var start = 0;
            while (start < bodyLines.length && bodyLines[start].isBlank())
                start++;
            var title = note.title;
            if ((title == null || title.isEmpty()) && start < bodyLines.length
                && bodyLines[start].matches("^\\s*#{1,6}\\s+.*")) {
                title = Checklist.plain(bodyLines[start]);
                start++;
            }
            titleLabel.setVisibility(title != null && !title.isEmpty() ? View.VISIBLE : View.GONE);
            titleLabel.setText(title);

            lines.removeAllViews();
            var inflater = LayoutInflater.from(context);
            var shown = 0;
            var hidden = 0;
            for (var i = start; i < bodyLines.length; i++) {
                var line = bodyLines[i];
                if (line.isBlank() && (shown == 0 || i == bodyLines.length - 1))
                    continue;
                if (shown == MAX_LINES) {
                    if (!line.isBlank())
                        hidden++;
                    continue;
                }
                shown++;
                var item = Checklist.parse(line);
                if (item == null) {
                    var label = (TextView)inflater.inflate(R.layout.item_note_line, lines, false);
                    label.setText(Checklist.plain(line));
                    lines.addView(label);
                    continue;
                }
                var label = (TextView)inflater.inflate(R.layout.item_note_checkbox, lines, false);
                label.setText(Checklist.plain(item.text()));
                label.setCompoundDrawablesRelativeWithIntrinsicBounds(
                    item.checked() ? R.drawable.ic_checkbox_marked : R.drawable.ic_checkbox_blank, 0, 0, 0);
                label.setPaintFlags(item.checked() ? label.getPaintFlags() | Paint.STRIKE_THRU_TEXT_FLAG
                                                   : label.getPaintFlags() & ~Paint.STRIKE_THRU_TEXT_FLAG);
                label.setAlpha(item.checked() ? 0.6f : 1f);
                label.setStateDescription(
                    context.getString(item.checked() ? R.string.note_item_checked : R.string.note_item_unchecked));
                var lineIndex = i;
                label.setOnClickListener(view -> listener.onToggleItem(note, lineIndex));
                lines.addView(label);
            }
            if (hidden > 0) {
                var more = (TextView)inflater.inflate(R.layout.item_note_more, lines, false);
                more.setText(context.getResources().getQuantityString(R.plurals.note_more_lines, hidden, hidden));
                lines.addView(more);
            }
        }
    }
}

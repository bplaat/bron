/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.react;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Consumer;
import java.util.function.Function;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import androidx.recyclerview.widget.DividerItemDecoration;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import org.jspecify.annotations.Nullable;

public class LazyColumn<T> {
    private static class ItemAdapter<T> extends RecyclerView.Adapter<ItemAdapter.ViewHolder> {
        private static final int VIEW_TYPE_HEADER = 0;
        private static final int VIEW_TYPE_ITEM = 1;
        private static final long HEADER_ID = -2;

        static class ViewHolder extends RecyclerView.ViewHolder {
            private final FrameLayout container;

            ViewHolder(FrameLayout container) {
                super(container);
                this.container = container;
                container.setLayoutParams(new RecyclerView.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            }
        }

        private final @Nullable Function<T, ?> keyExtractor;
        private final Map<Object, Long> ids = new HashMap<>();
        private List<T> items = List.of();
        private @Nullable Runnable header;
        private Consumer<T> renderer = item -> {};

        ItemAdapter(@Nullable Function<T, ?> keyExtractor) {
            this.keyExtractor = keyExtractor;
            setHasStableIds(keyExtractor != null);
        }

        void update(List<T> items, @Nullable Runnable header, Consumer<T> renderer) {
            this.items = items;
            this.header = header;
            this.renderer = renderer;
            notifyDataSetChanged();
        }

        private int headerCount() {
            return header != null ? 1 : 0;
        }

        @Override
        public int getItemCount() {
            return headerCount() + items.size();
        }

        @Override
        public int getItemViewType(int position) {
            return position < headerCount() ? VIEW_TYPE_HEADER : VIEW_TYPE_ITEM;
        }

        @Override
        public long getItemId(int position) {
            if (keyExtractor == null)
                return RecyclerView.NO_ID;
            if (position < headerCount())
                return HEADER_ID;
            // Number the keys, as RecyclerView does not allow colliding ids
            return ids.computeIfAbsent(
                keyExtractor.apply(items.get(position - headerCount())), key -> (long)ids.size());
        }

        @Override
        public ViewHolder onCreateViewHolder(ViewGroup parent, int viewType) {
            return new ViewHolder(new FrameLayout(parent.getContext()));
        }

        @Override
        public void onBindViewHolder(ViewHolder holder, int position) {
            var context = new BuildContext(holder.container.getContext(), holder.container);
            BuildContext.push(context);
            try {
                if (header != null && position == 0)
                    header.run();
                else
                    renderer.accept(items.get(position - headerCount()));
            } finally {
                context.cleanup();
                BuildContext.pop();
            }
        }
    }

    /** Draws dividers between the items, not below the header and the last item */
    private static class ItemDivider extends DividerItemDecoration {
        ItemDivider(Context context) {
            super(context, VERTICAL);
        }

        private boolean hasDivider(RecyclerView list, View view) {
            var position = list.getChildAdapterPosition(view);
            var adapter = list.getAdapter();
            return adapter != null && position != RecyclerView.NO_POSITION && position < adapter.getItemCount() - 1
                && adapter.getItemViewType(position) == ItemAdapter.VIEW_TYPE_ITEM;
        }

        @Override
        public void getItemOffsets(Rect outRect, View view, RecyclerView list, RecyclerView.State state) {
            var divider = getDrawable();
            outRect.set(0, 0, 0, divider != null && hasDivider(list, view) ? divider.getIntrinsicHeight() : 0);
        }

        @Override
        public void onDraw(Canvas canvas, RecyclerView list, RecyclerView.State state) {
            var divider = getDrawable();
            if (divider == null)
                return;
            for (var i = 0; i < list.getChildCount(); i++) {
                var view = list.getChildAt(i);
                if (hasDivider(list, view)) {
                    divider.setBounds(
                        0, view.getBottom(), list.getWidth(), view.getBottom() + divider.getIntrinsicHeight());
                    divider.draw(canvas);
                }
            }
        }
    }

    private final RecyclerView ref;

    public LazyColumn(List<T> items, Consumer<T> renderer) {
        this(items, (Runnable)null, (Function<T, ?>)null, renderer);
    }

    public LazyColumn(List<T> items, @Nullable Runnable header, Consumer<T> renderer) {
        this(items, header, (Function<T, ?>)null, renderer);
    }

    public LazyColumn(List<T> items, Function<T, ?> keyExtractor, Consumer<T> renderer) {
        this(items, (Runnable)null, keyExtractor, renderer);
    }

    public LazyColumn(List<T> items, Function<T, ?> keyExtractor, @Nullable Runnable header, Consumer<T> renderer) {
        this(items, header, keyExtractor, renderer);
    }

    @SuppressWarnings("unchecked")
    private LazyColumn(
        List<T> items, @Nullable Runnable header, @Nullable Function<T, ?> keyExtractor, Consumer<T> renderer) {
        var c = BuildContext.current();
        ref = c.slot(RecyclerView.class, () -> {
            var list = new RecyclerView(c.getContext());
            list.setLayoutManager(new LinearLayoutManager(c.getContext()));
            list.addItemDecoration(new ItemDivider(c.getContext()));
            list.setAdapter(new ItemAdapter<>(keyExtractor));
            return list;
        });
        ((ItemAdapter<T>)Objects.requireNonNull(ref.getAdapter())).update(items, header, renderer);
    }

    public LazyColumn<T> modifier(Modifier modifier) {
        modifier.applyTo(ref);
        modifier.applyLayoutTo(ref);
        return this;
    }
}

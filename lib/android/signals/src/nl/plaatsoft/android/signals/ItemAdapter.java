/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.List;
import java.util.Objects;
import java.util.function.Function;
import java.util.function.ToIntFunction;

import android.view.View;
import android.view.ViewGroup;
import androidx.recyclerview.widget.AsyncListDiffer;
import androidx.recyclerview.widget.DiffUtil;
import androidx.recyclerview.widget.RecyclerView;

import org.jspecify.annotations.Nullable;

/// A recycler view adapter that renders each row once with the bindings of a signal of its item. A new list is
/// compared with the old one on a background thread, so only the rows that changed are bound again. The rows are
/// disposed with the scope or effect that made the adapter.
public class ItemAdapter<T> extends RecyclerView.Adapter<ItemAdapter.Holder<T>> {
    /// Makes the view of a row, the item of a row can change but keeps the same view type
    public interface Renderer<T> {
        View render(ViewGroup parent, ReadSignal<T> item);
    }

    static final class Holder<T> extends RecyclerView.ViewHolder {
        final Signal<T> item;

        Holder(View view, Signal<T> item) {
            super(view);
            this.item = item;
        }
    }

    private static final Object CHANGED = new Object();

    private final ToIntFunction<T> viewType;
    private final Renderer<T> renderer;
    private final AsyncListDiffer<T> differ;
    private final Scope scope = new Scope();

    /// An adapter with one view type, the key tells which items are the same when a new list is compared
    public ItemAdapter(Function<T, ?> key, Renderer<T> renderer) {
        this(key, item -> 0, renderer);
    }

    /// An adapter with a view type for each item, the renderer picks the view with the item it gets
    public ItemAdapter(Function<T, ?> key, ToIntFunction<T> viewType, Renderer<T> renderer) {
        this.viewType = viewType;
        this.renderer = renderer;
        differ = createDiffer(key);
    }

    /// An adapter of a subclass that overrides `render` and for more view types `viewType`
    protected ItemAdapter(Function<T, ?> key) {
        viewType = this::viewType;
        renderer = this::render;
        differ = createDiffer(key);
    }

    /// The view type of an item in a subclass
    protected int viewType(T item) {
        return 0;
    }

    /// Makes the view of a row in a subclass, like `Renderer.render`
    protected View render(ViewGroup parent, ReadSignal<T> item) {
        throw new UnsupportedOperationException("A subclass overrides render");
    }

    private AsyncListDiffer<T> createDiffer(Function<T, ?> key) {
        return new AsyncListDiffer<>(this, new DiffUtil.ItemCallback<T>() {
            @Override
            public boolean areItemsTheSame(T oldItem, T newItem) {
                return Objects.equals(key.apply(oldItem), key.apply(newItem));
            }

            @Override
            public boolean areContentsTheSame(T oldItem, T newItem) {
                return ItemAdapter.this.areContentsTheSame(oldItem, newItem);
            }

            // A payload lets the row update its own views instead of fading to a new row
            @Override
            public Object getChangePayload(T oldItem, T newItem) {
                return CHANGED;
            }
        });
    }

    /// Shows a new list of items, a list must be a new instance to be compared
    public final void submit(List<T> items) {
        differ.submitList(items);
    }

    /// Shows a new list of items and runs a function when it is shown
    public final void submit(List<T> items, @Nullable Runnable onShown) {
        differ.submitList(items, onShown);
    }

    /// Whether a row shows the same for the new item, the items are equal by default
    protected boolean areContentsTheSame(T oldItem, T newItem) {
        return Objects.equals(oldItem, newItem);
    }

    /// The list of items that is shown
    public final List<T> getItems() {
        return differ.getCurrentList();
    }

    @Override
    public int getItemCount() {
        return differ.getCurrentList().size();
    }

    @Override
    public int getItemViewType(int position) {
        return viewType.applyAsInt(differ.getCurrentList().get(position));
    }

    @Override
    public Holder<T> onCreateViewHolder(ViewGroup parent, int type) {
        // The row renders with the first item of its view type, it gets its own item when it is bound
        var item = Signals.signal(firstOfType(type));
        return new Holder<>(scope.call(() -> renderer.render(parent, item)), item);
    }

    @Override
    public void onBindViewHolder(Holder<T> holder, int position) {
        holder.item.set(differ.getCurrentList().get(position));
    }

    private T firstOfType(int type) {
        for (var item : differ.getCurrentList()) {
            if (viewType.applyAsInt(item) == type)
                return item;
        }
        throw new IllegalStateException("No item of view type " + type);
    }
}

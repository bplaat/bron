/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.components;

import java.util.function.Supplier;

import android.content.Context;
import android.graphics.Rect;
import android.view.View;
import android.view.View.MeasureSpec;
import androidx.recyclerview.widget.ConcatAdapter;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.bassiemusic.R;

import org.jspecify.annotations.Nullable;

/** A grid with as many columns of covers as fit in its width */
public class CoverGridLayoutManager extends GridLayoutManager {
    private static final int MIN_COLUMNS = 2;

    private final int coverMinWidth;
    private @Nullable RecyclerView recyclerView;
    // The same space next to and between the covers, divided so that all covers get the same width
    private final RecyclerView.ItemDecoration spacing = new RecyclerView.ItemDecoration() {
        @Override
        public void getItemOffsets(Rect outRect, View view, RecyclerView parent, RecyclerView.State state) {
            var params = (GridLayoutManager.LayoutParams)view.getLayoutParams();
            if (params.getSpanSize() != 1)
                return;
            var space = parent.getResources().getDimensionPixelSize(R.dimen.cover_spacing);
            outRect.left = space - params.getSpanIndex() * space / getSpanCount();
            outRect.right = (params.getSpanIndex() + 1) * space / getSpanCount();
        }
    };

    public CoverGridLayoutManager(Context context) {
        super(context, MIN_COLUMNS);
        coverMinWidth = context.getResources().getDimensionPixelSize(R.dimen.cover_min_width);
        // The fast scroller needs the exact height of all rows
        setUsingSpansToEstimateScrollbarDimensions(true);
    }

    /** Gives only the covers one column, the rows of the other adapters are as wide as the list */
    public void setSpanSizeLookup(Supplier<ConcatAdapter> adapter) {
        setSpanSizeLookup(new SpanSizeLookup() {
            @Override
            public int getSpanSize(int position) {
                var isCover = adapter.get().getWrappedAdapterAndPosition(position).first instanceof CoverAdapter;
                return isCover ? 1 : getSpanCount();
            }
        });
    }

    @Override
    public void onMeasure(RecyclerView.Recycler recycler, RecyclerView.State state, int widthSpec, int heightSpec) {
        var columns = Math.max(MeasureSpec.getSize(widthSpec) / coverMinWidth, MIN_COLUMNS);
        if (columns != getSpanCount()) {
            setSpanCount(columns);
            if (recyclerView != null)
                recyclerView.invalidateItemDecorations();
        }
        super.onMeasure(recycler, state, widthSpec, heightSpec);
    }

    @Override
    public void onAttachedToWindow(RecyclerView recyclerView) {
        super.onAttachedToWindow(recyclerView);
        recyclerView.addItemDecoration(spacing);
        this.recyclerView = recyclerView;
    }

    @Override
    public void onDetachedFromWindow(RecyclerView recyclerView, RecyclerView.Recycler recycler) {
        recyclerView.removeItemDecoration(spacing);
        super.onDetachedFromWindow(recyclerView, recycler);
    }
}

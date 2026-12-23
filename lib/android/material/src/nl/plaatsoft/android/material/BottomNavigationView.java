/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.material;

import android.content.Context;
import android.util.AttributeSet;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

// A bottom navigation bar with the items of the `app:menu` resource
public class BottomNavigationView extends LinearLayout {
    public static interface OnItemSelectedListener {
        void onNavigationItemSelected(MenuItem item);
    }

    private final float maxWidth = getResources().getDimension(R.dimen.m3_content_max_width);
    private @Nullable OnItemSelectedListener onItemSelectedListener;

    @SuppressWarnings("this-escape")
    public BottomNavigationView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        var attributes = context.obtainStyledAttributes(attrs, R.styleable.BottomNavigationView);
        var menuId = attributes.getResourceId(R.styleable.BottomNavigationView_menu, 0);
        attributes.recycle();

        // The platform only creates menus for its own components, borrow the one of a popup menu
        var popupMenu = new PopupMenu(context, this);
        popupMenu.inflate(menuId);
        var menu = popupMenu.getMenu();
        for (var i = 0; i < menu.size(); i++) {
            var item = menu.getItem(i);
            var view = LayoutInflater.from(context).inflate(R.layout.m3_bottom_navigation_item, this, false);
            view.setId(item.getItemId());
            ((ImageView)view.findViewById(R.id.m3_bottom_navigation_item_icon)).setImageDrawable(item.getIcon());
            ((TextView)view.findViewById(R.id.m3_bottom_navigation_item_label)).setText(item.getTitle());
            view.setOnClickListener(v -> {
                if (onItemSelectedListener != null)
                    onItemSelectedListener.onNavigationItemSelected(item);
            });
            addView(view);
        }
    }

    // Keep the items together in the center on large screens
    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setWeightSum(getChildCount() * Math.max(1, MeasureSpec.getSize(widthMeasureSpec) / maxWidth));
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
    }

    // The listener is called for clicks by the user and selects the item itself
    public void setOnItemSelectedListener(OnItemSelectedListener onItemSelectedListener) {
        this.onItemSelectedListener = onItemSelectedListener;
    }

    public void setSelectedItemId(int itemId) {
        for (var i = 0; i < getChildCount(); i++) {
            var view = getChildAt(i);
            view.setSelected(view.getId() == itemId);
        }
    }
}

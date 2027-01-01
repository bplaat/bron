/*
 * Copyright (c) 2019-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.widget.ImageView;
import android.widget.PopupMenu;
import android.widget.ViewFlipper;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.material.BottomNavigationView;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.nos.android.R;
import nl.plaatsoft.nos.android.RssParser;
import nl.plaatsoft.nos.android.models.Article;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            openTab.set(0);
        }
    };

    private static record Tab(String url, String title, RecyclerView articlesList, int itemId, boolean hasFeatured,
        ItemAdapter<ArticleRow> articlesAdapter) {}

    /// An article of a list, the first one is featured in a list with one column
    private static record ArticleRow(Article article, boolean featured) {}

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Signal<Integer> openTab = signal(0);
    private int oldLanguage = -1;
    private int oldTheme = -1;

    private SwipeRefreshLayout swipeRefresh;
    private List<Tab> tabs;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_main);
        BottomNavigationView bottomNavigation = findViewById(R.id.main_bottom_navigation);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), bottomNavigation);
        if (savedInstanceState != null)
            openTab.set(savedInstanceState.getInt("openTab"));

        // Pull to refresh
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnChildScrollUpCallback(
            (parent, child) -> tabs.get(openTab.peek()).articlesList.canScrollVertically(-1));
        swipeRefresh.setOnRefreshListener(() -> fetchNewsData(tabs.get(openTab.peek()), false));

        findViewById(R.id.main_options_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Tabs
        tabs = List.of(tab("https://feeds.nos.nl/nosnieuwsalgemeen", R.string.main_latest_title,
                           R.id.main_latest_articles_list, R.id.main_latest_button),
            tab("https://feeds.nos.nl/nosnieuwseconomie", R.string.main_economy_title, R.id.main_economy_articles_list,
                R.id.main_economy_button),
            tab("https://feeds.nos.nl/nosnieuwspolitiek", R.string.main_politics_title,
                R.id.main_politics_articles_list, R.id.main_politics_button),
            tab("https://feeds.nos.nl/nosnieuwstech", R.string.main_tech_title, R.id.main_tech_articles_list,
                R.id.main_tech_button),
            tab("https://feeds.nos.nl/nossportalgemeen", R.string.main_sports_title, R.id.main_sports_articles_list,
                R.id.main_sports_button));
        text(findViewById(R.id.main_title_label), () -> tabs.get(openTab.get()).title);
        bind(findViewById(R.id.main_view_flipper), ViewFlipper::setDisplayedChild, openTab);
        bind(bottomNavigation, BottomNavigationView::setSelectedItemId, () -> tabs.get(openTab.get()).itemId);
        effect(() -> backCallback.setEnabled(openTab.get() != 0));
        for (var tab : tabs)
            fetchNewsData(tab, true);
        bottomNavigation.setOnItemSelectedListener(item -> {
            for (var i = 0; i < tabs.size(); i++) {
                if (tabs.get(i).itemId == item.getItemId())
                    openTab.set(i);
            }
        });

        // Show update alert
        UpdateAlert.checkAndShow(this, bottomNavigation,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/nos/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/nos/v%s");
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_settings) {
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    private void onSettingsClosed() {
        if (oldLanguage != -1 && oldTheme != -1) {
            var languageChanged =
                Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
            var themeChanged = oldTheme != settings.getTheme();
            if (languageChanged || themeChanged) {
                handler.post(() -> recreate());
            }
        }
    }

    @Override
    public void onSaveInstanceState(Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        savedInstanceState.putInt("openTab", openTab.peek());
    }

    private Tab tab(String url, int title, int articlesListId, int itemId) {
        RecyclerView articlesList = findViewById(articlesListId);
        var display = getResources().getDisplayMetrics();
        var columns = Math.min(Math.max(1, display.widthPixels / (int)(240 * display.density)), 4);
        articlesList.setLayoutManager(new GridLayoutManager(this, columns));
        var articlesAdapter = new ItemAdapter<ArticleRow>(
            row -> row.article().externUrl(), row -> row.featured() ? 1 : 0, (parent, row) -> {
                var view = LayoutInflater.from(this).inflate(
                    row.peek().featured() ? R.layout.item_article_featured : R.layout.item_article, parent, false);
                ImageView image = view.findViewById(R.id.article_item_image);
                bind(image,
                    (target, imageUrl)
                        -> FetchImageTask.with(this)
                            .load(imageUrl)
                            .width(target.getLayoutParams().width)
                            .fadeIn()
                            .loadingColor(getColor(R.color.loading_color))
                            .into(target)
                            .fetch(),
                    () -> row.get().article().imageUrl());
                text(view.findViewById(R.id.article_item_title_label), () -> row.get().article().title());
                text(view.findViewById(R.id.article_item_date_label), () -> row.get().article().relativeDate());
                view.setOnClickListener(v
                    -> startActivity(
                        new Intent(this, ArticleActivity.class).putExtra("article", row.peek().article())));
                return view;
            });
        // Restore the scroll position once the articles are fetched
        articlesAdapter.setStateRestorationPolicy(RecyclerView.Adapter.StateRestorationPolicy.PREVENT_WHEN_EMPTY);
        articlesList.setAdapter(articlesAdapter);
        return new Tab(url, getString(title), articlesList, itemId, columns == 1, articlesAdapter);
    }

    private void fetchNewsData(Tab tab, boolean loadFromCache) {
        FetchDataTask.with(this)
            .load(tab.url)
            .loadFromCache(loadFromCache)
            .saveToCache(true)
            .then(
                data
                -> {
                    swipeRefresh.setRefreshing(false);
                    try {
                        var articles = RssParser.parse(data);
                        tab.articlesAdapter.submit(IntStream.range(0, articles.size())
                                .mapToObj(i -> new ArticleRow(articles.get(i), tab.hasFeatured && i == 0))
                                .collect(Collectors.toList()));
                    } catch (Exception exception) {
                        Log.e(getPackageName(), "Can't parse articles", exception);
                    }
                },
                exception -> {
                    swipeRefresh.setRefreshing(false);
                    Log.e(getPackageName(), "Can't fetch articles", exception);
                })
            .fetch();
    }
}

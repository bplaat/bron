/*
 * Copyright (c) 2019-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.activities;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Objects;

import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MenuItem;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.TextView;
import android.widget.ViewFlipper;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.nos.android.R;
import nl.plaatsoft.nos.android.RssParser;
import nl.plaatsoft.nos.android.models.Article;
import nl.plaatsoft.nos.android.views.ArticlesAdapter;

import org.json.JSONArray;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            openTab(0, true);
        }
    };

    private static record Tab(String url, String title, RecyclerView articlesList, LinearLayout button) {}

    private final Handler handler = new Handler(Looper.getMainLooper());
    private int oldLanguage = -1;
    private int oldTheme = -1;

    private TextView titleLabel;
    private SwipeRefreshLayout swipeRefresh;
    private ViewFlipper viewFlipper;
    private ArrayList<Tab> tabs;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_main);
        useWindowInsets(findViewById(R.id.main_bottom_bar));

        // App bar
        titleLabel = findViewById(R.id.main_title_label);
        viewFlipper = findViewById(R.id.main_view_flipper);

        // Pull to refresh
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnChildScrollUpCallback(
            (parent, child) -> tabs.get(viewFlipper.getDisplayedChild()).articlesList.canScrollVertically(-1));
        swipeRefresh.setOnRefreshListener(() -> fetchNewsData(tabs.get(viewFlipper.getDisplayedChild()), false));

        findViewById(R.id.main_options_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.options, optionsMenu.getMenu());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Init tabs
        tabs = new ArrayList<>();
        tabs.add(new Tab("https://feeds.nos.nl/nosnieuwsalgemeen", getString(R.string.main_latest_title),
            findViewById(R.id.main_latest_articles_list), findViewById(R.id.main_latest_button)));
        tabs.add(new Tab("https://feeds.nos.nl/nosnieuwseconomie", getString(R.string.main_economy_title),
            findViewById(R.id.main_economy_articles_list), findViewById(R.id.main_economy_button)));
        tabs.add(new Tab("https://feeds.nos.nl/nosnieuwspolitiek", getString(R.string.main_politics_title),
            findViewById(R.id.main_politics_articles_list), findViewById(R.id.main_politics_button)));
        tabs.add(new Tab("https://feeds.nos.nl/nosnieuwstech", getString(R.string.main_tech_title),
            findViewById(R.id.main_tech_articles_list), findViewById(R.id.main_tech_button)));
        tabs.add(new Tab("https://feeds.nos.nl/nossportalgemeen", getString(R.string.main_sports_title),
            findViewById(R.id.main_sports_articles_list), findViewById(R.id.main_sports_button)));

        for (var i = 0; i < tabs.size(); i++) {
            var tab = tabs.get(i);
            var display = getResources().getDisplayMetrics();
            var columns = Math.min(Math.max(1, display.widthPixels / (int)(240 * display.density)), 4);
            tab.articlesList.setLayoutManager(new GridLayoutManager(this, columns));
            tab.articlesList.setAdapter(new ArticlesAdapter(columns == 1,
                article -> startActivity(new Intent(this, ArticleActivity.class).putExtra("article", article))));
            tab.button.setTag(i);
            tab.button.setOnClickListener(view -> openTab((int)view.getTag(), true));
            fetchNewsData(tab, true);
        }

        openTab(0, false);

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/nos/bob.toml",
            SettingsActivity.STORE_PAGE_URL);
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
        savedInstanceState.putInt("openTab", viewFlipper.getDisplayedChild());
    }

    @Override
    public void onRestoreInstanceState(Bundle savedInstanceState) {
        super.onRestoreInstanceState(savedInstanceState);
        openTab(savedInstanceState.getInt("openTab"), false);
    }

    private void openTab(int index, boolean withAnimation) {
        if (withAnimation && viewFlipper.getDisplayedChild() == index)
            return;

        var tab = tabs.get(index);
        titleLabel.setText(tab.title);

        var inAnim = viewFlipper.getInAnimation();
        if (!withAnimation)
            viewFlipper.setInAnimation(null);
        viewFlipper.setDisplayedChild(index);
        if (!withAnimation)
            viewFlipper.setInAnimation(inAnim);

        for (var i = 0; i < tabs.size(); i++)
            tabs.get(i).button.setSelected(i == index);

        backCallback.setEnabled(index != 0);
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
                        var articlesAdapter = (ArticlesAdapter)Objects.requireNonNull(tab.articlesList.getAdapter());
                        articlesAdapter.setArticles(RssParser.parse(data));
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

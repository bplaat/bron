/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package com.ycombinator.news;

import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup.MarginLayoutParams;
import android.webkit.CookieManager;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import androidx.activity.ComponentActivity;
import androidx.activity.EdgeToEdge;
import androidx.activity.OnBackPressedCallback;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;
import androidx.webkit.WebSettingsCompat;
import androidx.webkit.WebViewFeature;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

public class MainActivity extends ComponentActivity {
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            if (webviewPage.canGoBack())
                webviewPage.goBack();
        }
    };
    private @SuppressWarnings("null") WebView webviewPage;
    private @SuppressWarnings("null") SwipeRefreshLayout swipeRefresh;
    private final Signal<Boolean> disconnected = signal(false);
    // The webview can go back to another page than the home page
    private final Signal<Boolean> canGoBack = signal(false);

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        EdgeToEdge.enable(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        swipeRefresh = findViewById(R.id.main_swipe_refresh);
        webviewPage = findViewById(R.id.main_webview_page);
        getOnBackPressedDispatcher().addCallback(this, backCallback);

        // Keep the content out of the system bars, the webview scrolls under the navigation bar
        ViewCompat.setOnApplyWindowInsetsListener(getWindow().getDecorView(), (view, windowInsets) -> {
            var insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars()
                | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime());
            view.setPadding(insets.left, 0, insets.right, 0);
            ((MarginLayoutParams)swipeRefresh.getLayoutParams()).topMargin = insets.top;
            webviewPage.setClipToPadding(false);
            webviewPage.setPaddingRelative(0, 0, 0, insets.bottom);
            return windowInsets;
        });

        // Webview page
        webviewPage.setBackgroundColor(Color.TRANSPARENT);

        var webSettings = webviewPage.getSettings();
        webSettings.setJavaScriptEnabled(true);
        if ((getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES
            && WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) {
            WebSettingsCompat.setAlgorithmicDarkeningAllowed(webSettings, true);
        }

        // Pull to refresh
        swipeRefresh.setColorSchemeResources(R.color.accent_color);
        swipeRefresh.setProgressBackgroundColorSchemeResource(R.color.surface_color);
        swipeRefresh.setOnRefreshListener(() -> webviewPage.reload());

        // Disconnected page
        View disconnectedPage = findViewById(R.id.main_disconnected_page);
        visible(webviewPage, () -> !disconnected.get());
        visible(disconnectedPage, disconnected);
        effect(() -> backCallback.setEnabled(!disconnected.get() && canGoBack.get()));
        findViewById(R.id.main_disconnected_refresh_button).setOnClickListener(view -> webviewPage.reload());
        findViewById(R.id.main_disconnected_hero_button).setOnClickListener(view -> webviewPage.reload());

        // Webview handlers
        webviewPage.setWebViewClient(new WebViewClient() {
            @Override
            @SuppressWarnings("deprecation")
            public boolean shouldOverrideUrlLoading(
                @SuppressWarnings("null") WebView view, @SuppressWarnings("null") String url) {
                return shouldOverrideUrlLoading(Uri.parse(url));
            }

            @Override
            public boolean shouldOverrideUrlLoading(
                @SuppressWarnings("null") WebView view, @SuppressWarnings("null") WebResourceRequest request) {
                return shouldOverrideUrlLoading(request.getUrl());
            }

            private boolean shouldOverrideUrlLoading(Uri uri) {
                if ("https".equals(uri.getScheme()) && "news.ycombinator.com".equals(uri.getHost()))
                    return false;
                startActivity(new Intent(Intent.ACTION_VIEW, uri));
                return true;
            }

            @Override
            @SuppressWarnings("deprecation")
            public void onReceivedError(@SuppressWarnings("null") WebView view, int errorCode,
                @SuppressWarnings("null") String description, @SuppressWarnings("null") String failingUrl) {
                onReceivedError(view);
            }

            @Override
            public void onReceivedError(@SuppressWarnings("null") WebView view,
                @SuppressWarnings("null") WebResourceRequest webResourceRequest,
                @SuppressWarnings("null") WebResourceError webResourceError) {
                if (webResourceRequest.isForMainFrame()) {
                    onReceivedError(view);
                }
            }

            private void onReceivedError(WebView view) {
                view.stopLoading();
                swipeRefresh.setRefreshing(false);

                disconnected.set(true);
            }

            @Override
            public void onPageStarted(@SuppressWarnings("null") WebView view, @SuppressWarnings("null") String url,
                @SuppressWarnings("null") Bitmap favicon) {
                batch(() -> {
                    disconnected.set(false);
                    canGoBack.set(!"/".equals(Uri.parse(url).getPath()) && view.canGoBack());
                });

                super.onPageStarted(view, url, favicon);
            }

            @Override
            public void onPageFinished(@SuppressWarnings("null") WebView view, @SuppressWarnings("null") String url) {
                swipeRefresh.setRefreshing(false);
                var density = getResources().getDisplayMetrics().density;
                view.loadUrl("javascript:(function(){document.body.style.paddingBottom='"
                    + (int)(view.getPaddingBottom() / density) + "px'})();");

                CookieManager.getInstance().flush();
                super.onPageFinished(view, url);
            }
        });

        var url = getViewUrl(getIntent());
        webviewPage.loadUrl(url != null ? url : "https://news.ycombinator.com/");

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/hackernews/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/hackernews/v%s");
    }

    @Override
    public void onNewIntent(@SuppressWarnings("null") Intent intent) {
        super.onNewIntent(intent);
        var url = getViewUrl(intent);
        if (url != null)
            webviewPage.loadUrl(url);
    }

    private static @Nullable String getViewUrl(Intent intent) {
        return Intent.ACTION_VIEW.equals(intent.getAction()) ? intent.getDataString() : null;
    }
}

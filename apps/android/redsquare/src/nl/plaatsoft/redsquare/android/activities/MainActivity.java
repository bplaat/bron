/*
 * Copyright (c) 2020-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.redsquare.android.activities;

import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.LayoutInflater;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.TextView;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.recyclerview.widget.RecyclerView;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.fetch.FetchDataTask;
import nl.plaatsoft.android.signals.ItemAdapter;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.redsquare.android.Consts;
import nl.plaatsoft.redsquare.android.R;
import nl.plaatsoft.redsquare.android.components.GamePage;
import nl.plaatsoft.redsquare.android.models.Score;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity {
    private static final String ABOUT_WEBSITE_URL = "https://bplaat.nl/";
    private static final int PAGE_MENU = 0;
    private static final int PAGE_GAME = 1;
    private static final int PAGE_LOCAL_HIGHSCORE = 2;
    private static final int PAGE_GLOBAL_HIGHSCORE = 3;
    private static final int PAGE_HELP = 4;
    private static final int PAGE_SETTINGS = 5;
    private static final int LOADING = 0;
    private static final int LOADED = 1;
    private static final int ERROR = 2;

    private final Signal<Integer> page = signal(PAGE_MENU);
    private final Signal<@Nullable Result> gameover = signal(null);
    private final Signal<Integer> globalHighscoreState = signal(LOADING);
    private String versionName = "";
    private @SuppressWarnings("null") GamePage gamePage;

    /// The result of a finished game
    private record Result(int score, int seconds, int level) {}

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        WindowCompat.enableEdgeToEdge(getWindow());
        setContentView(R.layout.activity_main);

        gamePage = findViewById(R.id.game_page);
        if (savedInstanceState != null && savedInstanceState.getBoolean("settingsPageOpen", false))
            page.set(PAGE_SETTINGS);

        // Pages
        visible(findViewById(R.id.menu_page), () -> page.get() == PAGE_MENU);
        visible(gamePage, () -> page.get() == PAGE_GAME);
        visible(findViewById(R.id.gameover_page), () -> page.get() == PAGE_GAME && gameover.get() != null);
        visible(findViewById(R.id.local_highscore_page), () -> page.get() == PAGE_LOCAL_HIGHSCORE);
        visible(findViewById(R.id.global_highscore_page), () -> page.get() == PAGE_GLOBAL_HIGHSCORE);
        visible(findViewById(R.id.help_page), () -> page.get() == PAGE_HELP);
        visible(findViewById(R.id.settings_page), () -> page.get() == PAGE_SETTINGS);
        for (var button : new int[] {R.id.gameover_back_button, R.id.local_highscore_back_button,
                 R.id.global_highscore_back_button, R.id.help_back_button, R.id.settings_back_button})
            findViewById(button).setOnClickListener(view -> page.set(PAGE_MENU));

        // Menu page
        try {
            versionName = getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
            ((TextView)findViewById(R.id.menu_version_label)).setText("v" + versionName);
        } catch (NameNotFoundException exception) {
            Log.e(getPackageName(), "Can't get app version", exception);
        }
        findViewById(R.id.menu_about_label).setOnClickListener(view -> {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(ABOUT_WEBSITE_URL)));
        });

        // Game page
        findViewById(R.id.menu_play_button).setOnClickListener(view -> {
            batch(() -> {
                gameover.set(null);
                page.set(PAGE_GAME);
            });
            gamePage.post(() -> gamePage.start());
        });

        // Game Over page
        var scoreLabelString = getResources().getString(R.string.gameover_score_label);
        var timeLabelString = getResources().getString(R.string.gameover_time_label);
        var levelLabelString = getResources().getString(R.string.gameover_level_label);
        text(findViewById(R.id.gameover_score_label), () -> {
            var result = gameover.get();
            return result != null ? String.format(scoreLabelString, result.score()) : null;
        });
        text(findViewById(R.id.gameover_time_label), () -> {
            var result = gameover.get();
            return result != null ? String.format(timeLabelString, result.seconds() / 60, result.seconds() % 60) : null;
        });
        text(findViewById(R.id.gameover_level_label), () -> {
            var result = gameover.get();
            return result != null ? String.format(levelLabelString, result.level()) : null;
        });

        gamePage.setOnEventListener((score, seconds, level) -> {
            // Get product id
            FetchDataTask.with(this)
                .load(Consts.SCORE_SERVICE_URL
                    + "?action=getProduct&product=Android-RedSquare&os=Android&version=" + uriEncode(versionName))
                .then(productData -> {
                    try {
                        var productDataJSON = new JSONObject(new String(productData, StandardCharsets.UTF_8));
                        var productId = productDataJSON.getInt("pid");

                        // Get user id
                        FetchDataTask.with(this)
                            .load(Consts.SCORE_SERVICE_URL + "?action=getUser"
                                + "&username=" + uriEncode(settings.getName())
                                + "&nickname=" + uriEncode(settings.getName()) + "&ip=&country=&city=")
                            .then(userData -> {
                                try {
                                    var userDataJSON = new JSONObject(new String(userData, StandardCharsets.UTF_8));
                                    var userId = userDataJSON.getInt("uid");

                                    // Set score
                                    FetchDataTask.with(this)
                                        .load("https://service.plaatsoft.nl/?action=setScore"
                                            + "&pid=" + productId + "&uid=" + userId + "&dt=" + seconds
                                            + "&score=" + score + "&level=" + level)
                                        .fetch();
                                } catch (JSONException exception) {
                                    Log.e(getPackageName(), "Can't parse user id", exception);
                                }
                            })
                            .fetch();
                    } catch (JSONException exception) {
                        Log.e(getPackageName(), "Can't parse product id", exception);
                    }
                })
                .fetch();

            var scoresJSON = settings.getScores();
            scoresJSON.put(new Score(0, settings.getName(), seconds, score, level).toJSON());
            settings.setScores(scoresJSON);

            gameover.set(new Result(score, seconds, level));
        });

        // Local High Score page
        var localHighscoreAdapter = scoreAdapter();
        var localHighscoreList = (RecyclerView)findViewById(R.id.local_highscore_list);
        localHighscoreList.setAdapter(localHighscoreAdapter);

        findViewById(R.id.menu_local_highscore_button).setOnClickListener(view -> {
            try {
                var scores = new ArrayList<Score>();
                var scoresJSON = settings.getScores();
                for (var i = 0; i < scoresJSON.length(); i++) {
                    scores.add(Score.fromJSON(scoresJSON.getJSONObject(i)));
                }
                scores.sort((a, b) -> b.score() - a.score());
                localHighscoreAdapter.submit(scores);
            } catch (JSONException exception) {
                Log.e(getPackageName(), "Can't parse local highscores", exception);
            }
            page.set(PAGE_LOCAL_HIGHSCORE);
        });

        // Global High Score page
        var globalHighscoreAdapter = scoreAdapter();
        var globalHighscoreList = (RecyclerView)findViewById(R.id.global_highscore_list);
        globalHighscoreList.setAdapter(globalHighscoreAdapter);
        visible(globalHighscoreList, () -> globalHighscoreState.get() == LOADED);
        visible(findViewById(R.id.global_highscore_list_loading), () -> globalHighscoreState.get() == LOADING);
        visible(findViewById(R.id.global_highscore_list_error), () -> globalHighscoreState.get() == ERROR);

        findViewById(R.id.menu_global_highscore_button).setOnClickListener(view -> {
            batch(() -> {
                globalHighscoreState.set(LOADING);
                page.set(PAGE_GLOBAL_HIGHSCORE);
            });

            // Get product id
            FetchDataTask.with(this)
                .load(Consts.SCORE_SERVICE_URL
                    + "?action=getProduct&product=Android-RedSquare&os=Android&version=" + uriEncode(versionName))
                .then(productData -> {
                    try {
                        var productDataJSON = new JSONObject(new String(productData, StandardCharsets.UTF_8));
                        var productId = productDataJSON.getInt("pid");

                        // Get global highscores
                        FetchDataTask.with(this)
                            .load(Consts.SCORE_SERVICE_URL + "?action=getGlobalScore&pid=" + productId)
                            .then(
                                scoresData
                                -> {
                                    try {
                                        var scoresJSON = new JSONArray(new String(scoresData, StandardCharsets.UTF_8));
                                        var scores = new ArrayList<Score>();
                                        for (var i = 0; i < scoresJSON.length(); i++) {
                                            scores.add(Score.fromPlaatServiceJSON(scoresJSON.getJSONObject(i)));
                                        }
                                        globalHighscoreAdapter.submit(scores);
                                        globalHighscoreState.set(LOADED);
                                    } catch (JSONException exception) {
                                        Log.e(getPackageName(), "Can't parse global highscores", exception);
                                    }
                                },
                                exception -> {
                                    Log.e(getPackageName(), "Can't fetch global highscores", exception);
                                    globalHighscoreState.set(ERROR);
                                })
                            .fetch();
                    } catch (JSONException exception) {
                        Log.e(getPackageName(), "Can't parse product id", exception);
                    }
                })
                .fetch();
        });

        // Help and settings pages
        findViewById(R.id.menu_help_button).setOnClickListener(view -> page.set(PAGE_HELP));
        findViewById(R.id.menu_settings_button).setOnClickListener(view -> page.set(PAGE_SETTINGS));

        // Name input
        var settingsNameInput = (EditText)findViewById(R.id.settings_name_input);
        settingsNameInput.setText(settings.getName());
        settingsNameInput.setSelection(settingsNameInput.getText().length());
        settingsNameInput.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_DONE) {
                settings.setName(settingsNameInput.getText().toString());
                hideSystemUI();
            }
            return false;
        });

        // Language button
        var languages = new String[] {getResources().getString(R.string.settings_language_english),
            getResources().getString(R.string.settings_language_dutch),
            getResources().getString(R.string.settings_language_system)};
        var language = settings.getLanguage();
        ((TextView)findViewById(R.id.settings_language_label)).setText(languages[language]);
        findViewById(R.id.settings_language_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.settings_language_alert_title_label)
                .setSingleChoiceItems(languages, language,
                    (dialog, which) -> {
                        settings.setLanguage(which);
                        dialog.dismiss();
                        recreate();
                    })
                .setNegativeButton(R.string.settings_language_alert_cancel_button, null)
                .show();
        });

        // Theme button
        var themes = new String[] {getResources().getString(R.string.settings_theme_light),
            getResources().getString(R.string.settings_theme_dark),
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q
                ? getResources().getString(R.string.settings_theme_battery_saver)
                : getResources().getString(R.string.settings_theme_system)};
        var theme = settings.getTheme();
        ((TextView)findViewById(R.id.settings_theme_label)).setText(themes[theme]);
        findViewById(R.id.settings_theme_button).setOnClickListener(view -> {
            new AlertDialog.Builder(this)
                .setTitle(R.string.settings_theme_alert_title_label)
                .setSingleChoiceItems(themes, theme,
                    (dialog, which) -> {
                        settings.setTheme(which);
                        dialog.dismiss();
                        recreate();
                    })
                .setNegativeButton(R.string.settings_theme_alert_cancel_button, null)
                .show();
        });

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/redsquare/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/redsquare/v%s");
    }

    @Override
    public void onSaveInstanceState(@SuppressWarnings("null") Bundle savedInstanceState) {
        super.onSaveInstanceState(savedInstanceState);
        savedInstanceState.putBoolean("settingsPageOpen", page.get() == PAGE_SETTINGS);
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus)
            hideSystemUI();
    }

    @Override
    public void onResume() {
        super.onResume();
        if (page.get() == PAGE_GAME)
            gamePage.start();
    }

    @Override
    public void onPause() {
        if (gamePage.isRunning())
            gamePage.stop();
        super.onPause();
    }

    // The method with a Charset needs Android 13
    @SuppressWarnings("JdkObsolete")
    private @Nullable String uriEncode(String value) {
        try {
            return URLEncoder.encode(value, StandardCharsets.UTF_8.name());
        } catch (Exception exception) {
            return null;
        }
    }

    private void hideSystemUI() {
        var controller = WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView());
        controller.setSystemBarsBehavior(WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        controller.hide(WindowInsetsCompat.Type.systemBars());
    }

    private ItemAdapter<Score> scoreAdapter() {
        return new ItemAdapter<>(score -> score, (parent, score) -> {
            var view = LayoutInflater.from(this).inflate(R.layout.item_score, parent, false);
            text(view.findViewById(R.id.score_name), () -> score.get().name());
            text(view.findViewById(R.id.score_score), () -> String.valueOf(score.get().score()));
            return view;
        });
    }
}

/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.stream.Collectors;
import java.util.stream.Stream;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager.NameNotFoundException;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.content.IntentCompat;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.drawerlayout.widget.DrawerLayout;
import androidx.recyclerview.widget.RecyclerView;
import androidx.viewpager2.widget.MarginPageTransformer;
import androidx.viewpager2.widget.ViewPager2;

import nl.plaatsoft.android.alerts.UpdateAlert;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.bible.R;
import nl.plaatsoft.bible.Settings;
import nl.plaatsoft.bible.models.Bible;
import nl.plaatsoft.bible.models.Book;
import nl.plaatsoft.bible.models.Chapter;
import nl.plaatsoft.bible.models.Song;
import nl.plaatsoft.bible.models.SongBundle;
import nl.plaatsoft.bible.models.Verse;
import nl.plaatsoft.bible.services.BibleService;
import nl.plaatsoft.bible.services.DailyVerseService;
import nl.plaatsoft.bible.services.SongBundleService;
import nl.plaatsoft.bible.views.BooksDialogBuilder;
import nl.plaatsoft.bible.views.ChapterPagesAdapter;
import nl.plaatsoft.bible.views.IndexDialogBuilder;
import nl.plaatsoft.bible.views.SongPagesAdapter;

import org.jspecify.annotations.Nullable;

public class MainActivity extends BaseActivity implements PopupMenu.OnMenuItemClickListener {
    private static final int PAGE_NO_BIBLES = 0;
    private static final int PAGE_CHAPTER = 1;
    private static final int PAGE_CHAPTER_NOT_AVAILABLE = 2;
    private static final int PAGE_SONG = 3;

    private final ActivityResultLauncher<Intent> searchLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), this::onSearchClosed);
    private final ActivityResultLauncher<Intent> settingsLauncher =
        registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> onSettingsClosed());
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            drawer.closeDrawer(Gravity.START);
        }
    };

    // Views
    private @SuppressWarnings("null") DrawerLayout drawer;
    private @SuppressWarnings("null") LinearLayout drawerBibles;
    private @SuppressWarnings("null") LinearLayout drawerSongBundles;
    private @SuppressWarnings("null") TextView nameButton;
    private @SuppressWarnings("null") TextView indexButton;
    private @SuppressWarnings("null") ViewPager2 chapterPager;
    private @SuppressWarnings("null") ViewPager2 songPager;
    private final ChapterPagesAdapter chapterPagesAdapter = new ChapterPagesAdapter();
    private final SongPagesAdapter songPagesAdapter = new SongPagesAdapter();

    // State
    private final Signal<Integer> page = signal(PAGE_CHAPTER);
    private final Signal<String> title = signal("");
    private final Signal<String> index = signal("");
    // The path of the open bible or song bundle, the drawer shows it selected
    private final Signal<String> openPath = signal("");
    private final Signal<Boolean> drawerOpen = signal(false);
    private BibleService bibleService = BibleService.getInstance();
    private SongBundleService songBundleService = SongBundleService.getInstance();
    private Handler handler = new Handler(Looper.getMainLooper());
    private String appVersionName = "";
    private List<Bible> bibles = List.of();
    private List<SongBundle> songBundles = List.of();

    private int openType = -1;
    private @Nullable Bible openBible;
    private @Nullable Book openBook;
    private @Nullable Chapter openChapter;
    private @Nullable String lastBookKey;
    private int lastChapterNumber;
    private int lastChapterScroll;
    private @Nullable SongBundle openSongBundle;
    private @Nullable Song openSong;
    private @Nullable AlertDialog dialog;

    private int oldFont;
    private int oldLanguage;
    private int oldTheme;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        setContentView(R.layout.activity_main);
        drawer = findViewById(R.id.main_drawer);
        drawerBibles = findViewById(R.id.main_drawer_bibles);
        drawerSongBundles = findViewById(R.id.main_drawer_song_bundles);
        nameButton = findViewById(R.id.main_name_button);
        indexButton = findViewById(R.id.main_index_button);
        chapterPager = findViewById(R.id.main_chapter_pager);
        ScrollView chapterNotAvailablePage = findViewById(R.id.main_chapter_not_available_page);
        ScrollView noBiblesPage = findViewById(R.id.main_no_bibles_page);
        songPager = findViewById(R.id.main_song_pager);
        EdgeToEdgeUtils.applyWindowInsets(
            getWindow(), findViewById(R.id.main_drawer_scroll), chapterNotAvailablePage, noBiblesPage);

        // Pages
        var hasContent = computed(() -> page.get() != PAGE_NO_BIBLES);
        text(nameButton, title);
        text(indexButton, index);
        bind(nameButton, View::setClickable, () -> hasContent.get() && page.get() != PAGE_SONG);
        visible(indexButton, hasContent);
        visible(findViewById(R.id.main_search_button), hasContent);
        visible(noBiblesPage, () -> !hasContent.get());
        visible(chapterPager, () -> page.get() == PAGE_CHAPTER);
        visible(chapterNotAvailablePage, () -> page.get() == PAGE_CHAPTER_NOT_AVAILABLE);
        visible(songPager, () -> page.get() == PAGE_SONG);

        // Let the pages scroll behind the navigation bar
        ViewCompat.setOnApplyWindowInsetsListener(findViewById(R.id.main_pages), (view, windowInsets) -> {
            var bottomInset = windowInsets
                                  .getInsets(WindowInsetsCompat.Type.systemBars()
                                      | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime())
                                  .bottom;
            chapterPagesAdapter.setBottomInset(bottomInset);
            songPagesAdapter.setBottomInset(bottomInset);
            return windowInsets;
        });

        // Extend the drawer behind the status bar
        ViewCompat.setOnApplyWindowInsetsListener(findViewById(R.id.main_drawer_panel), (view, windowInsets) -> {
            var insets =
                windowInsets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            view.setPadding(0, insets.top, 0, 0);
            return windowInsets;
        });

        // Menu button
        findViewById(R.id.main_menu_button).setOnClickListener(view -> drawer.openDrawer(Gravity.START));

        // Name button
        nameButton.setOnClickListener(view -> {
            if (openType == Settings.OPEN_TYPE_BIBLE) {
                dialog = new BooksDialogBuilder(this, Objects.requireNonNull(openBible).testaments(),
                    openBook != null ? openBook.key() : settings.getOpenBook(), book -> {
                        Objects.requireNonNull(dialog).dismiss();
                        openChapter(book.key(), book.chapters().get(0).number());
                    }).show();
            }
        });

        // Index button
        indexButton.setOnClickListener(view -> {
            if (openType == Settings.OPEN_TYPE_BIBLE) {
                if (openChapter == null)
                    return;
                var book = Objects.requireNonNull(openBook);
                var chapters = book.chapters();
                var activePosition = -1;
                for (var i = 0; i < chapters.size(); i++) {
                    if (chapters.get(i).number() == Objects.requireNonNull(openChapter).number())
                        activePosition = i;
                }
                dialog = new IndexDialogBuilder(this, R.string.main_chapter_alert_title_label,
                    chapters.stream().map(chapter -> String.valueOf(chapter.number())).collect(Collectors.toList()),
                    activePosition, position -> {
                        Objects.requireNonNull(dialog).dismiss();
                        openChapter(book.key(), chapters.get(position).number());
                    }).show();
            }
            if (openType == Settings.OPEN_TYPE_SONG_BUNDLE) {
                var songs = Objects.requireNonNull(openSongBundle).songs();
                dialog = new IndexDialogBuilder(this, R.string.main_song_alert_title_label,
                    songs.stream().map(Song::number).collect(Collectors.toList()),
                    songPagesAdapter.indexOf(Objects.requireNonNull(openSong).number()), position -> {
                        Objects.requireNonNull(dialog).dismiss();
                        openSong(songs.get(position).number(), 0);
                    }).show();
            }
        });

        // Search button
        findViewById(R.id.main_search_button)
            .setOnClickListener(view -> searchLauncher.launch(new Intent(this, SearchActivity.class)));

        // Options menu button
        findViewById(R.id.main_options_menu_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            if (openType == Settings.OPEN_TYPE_BIBLE) {
                optionsMenu.getMenuInflater().inflate(R.menu.options_bible, optionsMenu.getMenu());
                optionsMenu.getMenu().findItem(R.id.menu_options_last_open_chapter).setVisible(lastBookKey != null);
            }
            if (openType == Settings.OPEN_TYPE_SONG_BUNDLE)
                optionsMenu.getMenuInflater().inflate(R.menu.options_song_bundle, optionsMenu.getMenu());
            if (openType == -1)
                optionsMenu.getMenu().add(0, R.id.menu_options_settings, 0, R.string.menu_options_settings);
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        // Drawer
        drawer.setScrimColor(getColor(R.color.drawer_scrim_color));
        drawer.addDrawerListener(new DrawerLayout.SimpleDrawerListener() {
            @Override
            public void onDrawerOpened(View drawerView) {
                drawerOpen.set(true);
            }

            @Override
            public void onDrawerClosed(View drawerView) {
                drawerOpen.set(false);
            }
        });
        effect(() -> backCallback.setEnabled(drawerOpen.get()));

        // App bar title uses the bible font
        nameButton.setTypeface(settings.getFontTypeface());
        indexButton.setTypeface(settings.getFontTypeface());

        // Chapter and song pages, with a gap between pages while swiping
        var pageMargin = getResources().getDimensionPixelSize(R.dimen.page_margin);
        chapterPager.setPageTransformer(new MarginPageTransformer(pageMargin));
        songPager.setPageTransformer(new MarginPageTransformer(pageMargin));
        chapterPagesAdapter.setTypeface(settings.getFontTypeface());
        chapterPager.setAdapter(chapterPagesAdapter);
        chapterPager.registerOnPageChangeCallback(new ViewPager2.OnPageChangeCallback() {
            @Override
            public void onPageSelected(int position) {
                onChapterSelected(position);
            }

            @Override
            public void onPageScrollStateChanged(int state) {
                // Jump from a wrapped copy to its real page once the swipe settles
                if (state != ViewPager2.SCROLL_STATE_IDLE)
                    return;
                var position = chapterPagesAdapter.unwrapPosition(chapterPager.getCurrentItem());
                if (position != chapterPager.getCurrentItem())
                    chapterPager.setCurrentItem(position, false);
            }
        });
        songPagesAdapter.setTypeface(settings.getFontTypeface());
        songPager.setAdapter(songPagesAdapter);
        songPager.registerOnPageChangeCallback(new ViewPager2.OnPageChangeCallback() {
            @Override
            public void onPageSelected(int position) {
                onSongSelected(position);
            }
        });

        // Install bibles from assets and open last opened bible
        try {
            appVersionName = getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (NameNotFoundException exception) {
            Log.e(getPackageName(), "Can't get app version", exception);
        }
        Runnable installAssetsAndOpen = () -> {
            var skipExisting = settings.getInstalledAssetsVersion().equals(appVersionName);
            settings.setInstalledAssetsVersion(appVersionName);
            bibleService.installBiblesFromAssets(this, skipExisting);
            songBundleService.installSongBundlesFromAssets(this, skipExisting);

            bibles = bibleService.getInstalledBibles(this);
            songBundles = songBundleService.getInstalledSongBundles(this);
            handler.post(() -> {
                populateDrawer();
                openFromSettings();
                handleNotificationIntent(getIntent());
            });
        };
        installAssetsAndOpen.run();

        // Show update alert
        UpdateAlert.checkAndShow(this,
            "https://raw.githubusercontent.com/bplaat/bron/refs/heads/master/apps/android/bible/bob.toml",
            "https://github.com/bplaat/bron/releases/tag/bible/v%s");
    }

    @Override
    public void onNewIntent(@SuppressWarnings("null") Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleNotificationIntent(intent);
    }

    private void handleNotificationIntent(@Nullable Intent intent) {
        if (intent == null)
            return;
        var bookKey = intent.getStringExtra(DailyVerseService.NOTIFICATION_BOOK_KEY);
        if (bookKey == null)
            return;
        var chapterNumber = intent.getIntExtra(DailyVerseService.NOTIFICATION_CHAPTER_NUMBER, 1);
        var verseId = intent.getIntExtra(DailyVerseService.NOTIFICATION_VERSE_ID, -1);
        if (openType != Settings.OPEN_TYPE_BIBLE) {
            saveScroll();
            settings.setOpenType(Settings.OPEN_TYPE_BIBLE);
            openFromSettings();
        }
        if (chapterPagesAdapter.indexOf(bookKey, chapterNumber) != -1)
            openChapter(bookKey, chapterNumber, 0, verseId);
    }

    @Override
    public boolean onMenuItemClick(@SuppressWarnings("null") MenuItem item) {
        if (item.getItemId() == R.id.menu_options_last_open_chapter) {
            if (lastBookKey != null)
                openBookAndChapter(Objects.requireNonNull(lastBookKey), lastChapterNumber, lastChapterScroll);
            return true;
        }

        if (item.getItemId() == R.id.menu_options_random_verse) {
            var openBibleTestaments = Objects.requireNonNull(openBible).testaments();
            var randomTestament = openBibleTestaments.get((int)(Math.random() * openBibleTestaments.size()));
            var randomBook = randomTestament.books().get((int)(Math.random() * randomTestament.books().size()));
            var randomChapter =
                Objects.requireNonNull(bibleService.readChapter(this, Objects.requireNonNull(openBible).path(),
                    randomBook.key(), (int)(Math.random() * randomBook.chapters().size()) + 1));

            var realVerses = new ArrayList<Verse>();
            for (var verse : randomChapter.verses()) {
                if (!verse.isSubtitle())
                    realVerses.add(verse);
            }
            var randomVerse = realVerses.get((int)(Math.random() * realVerses.size()));
            openChapter(randomBook.key(), randomChapter.number(), 0, randomVerse.id());
            return true;
        }

        if (item.getItemId() == R.id.menu_options_random_song) {
            var openSongBundleSongs = Objects.requireNonNull(openSongBundle).songs();
            var randomSong = openSongBundleSongs.get((int)(Math.random() * openSongBundleSongs.size()));
            openSong(randomSong.number(), 0);
            return true;
        }

        if (item.getItemId() == R.id.menu_options_settings) {
            oldFont = settings.getFont();
            oldLanguage = settings.getLanguage();
            oldTheme = settings.getTheme();
            settingsLauncher.launch(new Intent(this, SettingsActivity.class));
            return true;
        }
        return false;
    }

    private void onSearchClosed(ActivityResult result) {
        var data = result.getData();
        if (result.getResultCode() == RESULT_OK && data != null) {
            if (openType == Settings.OPEN_TYPE_BIBLE) {
                var book =
                    Objects.requireNonNull(IntentCompat.getSerializableExtra(data, SearchActivity.BOOK, Book.class));
                var chapter = Objects.requireNonNull(
                    IntentCompat.getSerializableExtra(data, SearchActivity.CHAPTER, Chapter.class));
                openChapter(book.key(), chapter.number(), 0, data.getIntExtra(SearchActivity.HIGHLIGHT_VERSE, -1));
            }
            if (openType == Settings.OPEN_TYPE_SONG_BUNDLE)
                openSong(
                    Objects.requireNonNull(IntentCompat.getSerializableExtra(data, SearchActivity.SONG, Song.class))
                        .number(),
                    0);
        }
    }

    private void onSettingsClosed() {
        if (oldFont != settings.getFont()) {
            nameButton.setTypeface(settings.getFontTypeface());
            indexButton.setTypeface(settings.getFontTypeface());
            chapterPagesAdapter.setTypeface(settings.getFontTypeface());
            songPagesAdapter.setTypeface(settings.getFontTypeface());
            openFromSettings();
        }
        var languageChanged =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && oldLanguage != settings.getLanguage();
        var themeChanged = oldTheme != settings.getTheme();
        if (languageChanged || themeChanged)
            handler.post(() -> recreate());
    }

    @Override
    public void onPause() {
        saveScroll();
        super.onPause();
    }

    // The last opened bible or song bundle isn't always installed, open the first one instead
    private static String getInstalledPath(Stream<String> paths, String openPath) {
        var installedPaths = paths.collect(Collectors.toList());
        return installedPaths.contains(openPath) ? openPath : installedPaths.get(0);
    }

    private void openFromSettings() {
        if (songBundles.isEmpty())
            settings.setOpenType(Settings.OPEN_TYPE_BIBLE);
        openType = settings.getOpenType();
        if (openType == Settings.OPEN_TYPE_BIBLE && bibles.isEmpty()) {
            openType = -1;
            batch(() -> {
                title.set(getString(R.string.app_name));
                page.set(PAGE_NO_BIBLES);
            });
        }

        if (openType == Settings.OPEN_TYPE_BIBLE) {
            settings.setOpenBible(getInstalledPath(bibles.stream().map(Bible::path), settings.getOpenBible()));
            var bible = bibleService.readBible(this, settings.getOpenBible(), true);
            openBible = bible;
            chapterPagesAdapter.setBible(bible);
            openBookAndChapter(settings.getOpenBook(), settings.getOpenChapter(), settings.getOpenChapterScroll());
        }

        if (openType == Settings.OPEN_TYPE_SONG_BUNDLE) {
            settings.setOpenSongBundle(
                getInstalledPath(songBundles.stream().map(SongBundle::path), settings.getOpenSongBundle()));
            var songBundle = songBundleService.readSongBundle(this, settings.getOpenSongBundle());
            openSongBundle = songBundle;
            songPagesAdapter.setSongBundle(songBundle);
            openSong(settings.getOpenSongNumber(), settings.getOpenSongScroll());
        }
        openPath.set(openType == Settings.OPEN_TYPE_BIBLE ? settings.getOpenBible() : settings.getOpenSongBundle());
    }

    private void openBookAndChapter(String bookKey, int chapterNumber, int scrollY) {
        if (chapterPagesAdapter.indexOf(bookKey, chapterNumber) != -1) {
            openChapter(bookKey, chapterNumber, scrollY, -1);
            return;
        }

        // When book or chapter not available, show not available page
        Book book = null;
        for (var testament : Objects.requireNonNull(openBible).testaments()) {
            for (var otherBook : testament.books()) {
                if (otherBook.key().equals(bookKey))
                    book = otherBook;
            }
        }
        openBook = null;
        openChapter = null;
        var bookName = book != null ? book.name() : bookKey + "?";
        batch(() -> {
            title.set(bookName);
            index.set(String.valueOf(chapterNumber));
            page.set(PAGE_CHAPTER_NOT_AVAILABLE);
        });
    }

    private void openChapter(String bookKey, int chapterNumber) {
        openChapter(bookKey, chapterNumber, 0, -1);
    }

    private void openChapter(String bookKey, int chapterNumber, int scrollY, int highlightVerseId) {
        // Remember the chapter we jump away from
        var book = openBook;
        var chapter = openChapter;
        if (book != null && chapter != null && !(book.key().equals(bookKey) && chapter.number() == chapterNumber)) {
            lastBookKey = book.key();
            lastChapterNumber = chapter.number();
            lastChapterScroll = getPageScrollY(chapterPager, chapterPager.getCurrentItem());
        }

        var position = chapterPagesAdapter.indexOf(bookKey, chapterNumber);
        chapterPagesAdapter.setPending(position, scrollY, highlightVerseId);
        page.set(PAGE_CHAPTER);
        if (chapterPager.getCurrentItem() == position)
            onChapterSelected(position);
        else
            chapterPager.setCurrentItem(position, false);
    }

    private void onChapterSelected(int position) {
        var chapterPage = chapterPagesAdapter.getPage(position);
        openBook = chapterPage.book();
        openChapter = chapterPage.chapter();
        settings.setOpenBook(chapterPage.book().key());
        settings.setOpenChapter(chapterPage.chapter().number());
        batch(() -> {
            title.set(chapterPage.book().name());
            index.set(String.valueOf(chapterPage.chapter().number()));
        });
    }

    private void openSong(String songNumber, int scrollY) {
        var position = Math.max(songPagesAdapter.indexOf(songNumber), 0);
        songPagesAdapter.setPending(position, scrollY);
        page.set(PAGE_SONG);
        if (songPager.getCurrentItem() == position)
            onSongSelected(position);
        else
            songPager.setCurrentItem(position, false);
    }

    private void onSongSelected(int position) {
        var song = songPagesAdapter.getSong(position);
        openSong = song;
        settings.setOpenSongNumber(song.number());
        var songBundleName = Objects.requireNonNull(openSongBundle).name();
        batch(() -> {
            title.set(songBundleName);
            index.set(song.number());
        });
    }

    private static int getPageScrollY(ViewPager2 pager, int position) {
        var holder = ((RecyclerView)pager.getChildAt(0)).findViewHolderForAdapterPosition(position);
        return holder != null ? holder.itemView.getScrollY() : 0;
    }

    private void saveScroll() {
        if (openType == Settings.OPEN_TYPE_BIBLE && openChapter != null)
            settings.setOpenChapterScroll(getPageScrollY(chapterPager, chapterPager.getCurrentItem()));
        if (openType == Settings.OPEN_TYPE_SONG_BUNDLE)
            settings.setOpenSongScroll(getPageScrollY(songPager, songPager.getCurrentItem()));
    }

    private void populateDrawer() {
        drawerBibles.removeAllViews();
        for (var bible : bibles) {
            addDrawerItem(drawerBibles, bible.path(), bible.name(), bible.language(), () -> {
                settings.setOpenType(Settings.OPEN_TYPE_BIBLE);
                settings.setOpenBible(bible.path());
            });
        }

        drawerSongBundles.removeAllViews();
        for (var songBundle : songBundles) {
            addDrawerItem(drawerSongBundles, songBundle.path(), songBundle.name(), songBundle.language(), () -> {
                settings.setOpenType(Settings.OPEN_TYPE_SONG_BUNDLE);
                settings.setOpenSongBundle(songBundle.path());
                if (openSongBundle != null && !songBundle.path().equals(Objects.requireNonNull(openSongBundle).path()))
                    settings.setOpenSongNumber("1");
            });
        }
    }

    private void addDrawerItem(LinearLayout group, String path, String name, String language, Runnable onSelect) {
        var item = new LinearLayout(this, null, 0, R.style.DrawerItem);
        item.setLayoutParams(new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        // Only the selected state changes, so the background color animates
        bind(item, View::setSelected, () -> openPath.get().equals(path));
        item.setOnClickListener(view -> {
            saveScroll();
            onSelect.run();
            openFromSettings();
            drawer.closeDrawer(Gravity.START);
        });
        group.addView(item);

        var label = new TextView(this, null, 0, R.style.DrawerItemLabel);
        label.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        label.setText(name);
        item.addView(label);

        var meta = new TextView(this, null, 0, R.style.Widget_Material3_ListItem_TrailingText);
        if (language.equals("en"))
            meta.setText(R.string.settings_language_english);
        if (language.equals("nl"))
            meta.setText(R.string.settings_language_dutch);
        if (language.equals("de"))
            meta.setText(R.string.settings_language_german);
        item.addView(meta);
    }
}

package app.onescreen;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.app.ApplicationExitInfo;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.TextView;


import java.io.BufferedReader;
import java.io.File;
import java.io.FileReader;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.function.Consumer;

/** The library. A game starts from it with a tap, and holding a game opens the page with all that belongs to it. */
public final class MainActivity extends Activity {
    private static final String GAME = Library.GAME;
    private static final String UPDATE = Library.UPDATE;
    private static final String DLC = Library.DLC;
    private static final String STARTED = "started";
    /** The home screen shortcut. Shortcuts hold this name, so it must stay. */
    private static final String PLAY = "app.onescreen.PLAY";
    /** The app entry that starts the game at once, in AndroidManifest.xml. Front ends hold this name. */
    private static final String PLAY_ENTRY = "app.onescreen.Play";
    /** From the game that is closing, for this menu instead of the game. */
    static final String MENU = "app.onescreen.MENU";
    /** From the game that is closing, to start another one after it. */
    static final String SWITCH = "app.onescreen.SWITCH";
    /** With PLAY or SWITCH, the title ID of the game to start. Without it, the chosen one starts. */
    static final String TITLE = "title";
    /** How long a closing game may take, in milliseconds. */
    private static final int CLOSING = 5000;

    /** Where a game runs, see AndroidManifest.xml. */
    private static final String PROCESS = ":game";

    interface Job {
        String run(Files.Progress progress) throws IOException;
    }

    SharedPreferences prefs;
    Library library;
    final Storage storage = new Storage(this);
    final Folders folders = new Folders(this);
    private Drivers drivers;
    private final KitsPage kits = new KitsPage(this);
    /** How the library shows the games, one of Shelf.VIEWS. */
    private static final String VIEW = "view";
    private Shelf shelf;
    private Update update;
    /** The page that is open, or null. */
    private Section page;
    private Options options;
    /** Visible to file managers and over USB. Holds the log. */
    File shared;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        prefs = getSharedPreferences("launcher", MODE_PRIVATE);
        library = new Library(this, prefs);
        drivers = new Drivers(this);
        update = new Update(this, prefs, this::gameRuns, this::refresh);
        Library.tryKits(storage.data());
        // From version 0.1.0, which needed a converted copy of the game's code. Now it is made at each start.
        try {
            Files.delete(new File(getFilesDir(), "code"));
        } catch (IOException e) {
            Log.w("Hingeless", e);
        }
        shared = storage.shared();
        if (state == null && SWITCH.equals(getIntent().getAction())) {
            build();
            change(getIntent());
            return;
        }
        if (state == null && plays(getIntent())) {
            take(getIntent());
            if (play()) {
                finish();
            } else {
                // Something is in the way. Show the menu behind the message about it.
                build();
            }
            return;
        }
        if (!MENU.equals(getIntent().getAction()) && overGame()) {
            finish();
            return;
        }
        build();
    }

    private static boolean plays(Intent intent) {
        return PLAY.equals(intent.getAction())
                || intent.getComponent() != null && PLAY_ENTRY.equals(intent.getComponent().getClassName());
    }

    /** A start of the game while this menu is open. Quitting then leads back to where that start came from. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (SWITCH.equals(intent.getAction())) {
            change(intent);
        } else if (plays(intent)) {
            take(intent);
            if (play()) {
                finish();
            }
        }
    }

    /** Choose the game a shortcut is for. */
    private void take(Intent intent) {
        String title = intent.getStringExtra(TITLE);
        if (title != null && library.games().contains(title)) {
            library.choose(title);
        }
    }

    /** Start another game once the one that is closing has put its files away. Its process has to be gone. */
    private void change(Intent intent) {
        take(intent);
        long until = SystemClock.uptimeMillis() + CLOSING;
        Handler handler = new Handler(getMainLooper());
        handler.post(new Runnable() {
            @Override
            public void run() {
                if (!gameRuns()) {
                    play();
                } else if (SystemClock.uptimeMillis() < until) {
                    handler.postDelayed(this, 50);
                }
            }
        });
    }

    boolean gameRuns() {
        List<ActivityManager.RunningAppProcessInfo> all = getSystemService(ActivityManager.class).getRunningAppProcesses();
        return all != null && all.stream().anyMatch(process -> process.processName.endsWith(PROCESS));
    }

    /** After a start from the shortcut the game is alone, and the app icon opens this on top of it. */
    private boolean overGame() {
        for (ActivityManager.AppTask task : getSystemService(ActivityManager.class).getAppTasks()) {
            ActivityManager.RecentTaskInfo info = task.getTaskInfo();
            if (info.taskId == getTaskId() && info.baseActivity != null
                    && GameActivity.class.getName().equals(info.baseActivity.getClassName())) {
                return true;
            }
        }
        return false;
    }

    @Override
    protected void onResume() {
        super.onResume();
        refresh();
        update.resumed();
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        // Another width can need the other layout.
        build();
        refresh();
    }

    private void build() {
        setContentView(R.layout.library);
        shelf = new Shelf(this, library, MainActivity::storageGranted, title -> {
            library.choose(title);
            play();
        }, this::gamePage);
        findViewById(R.id.update).setOnClickListener(view -> update.ask());
        findViewById(R.id.view).setOnClickListener(view -> chooseView());
        findViewById(R.id.add).setOnClickListener(view -> addGames());
        findViewById(R.id.first).setOnClickListener(view -> folders.addFolder(Library.GAME_FOLDERS, () -> { }));
        findViewById(R.id.one).setOnClickListener(view -> chooseGame());
        findViewById(R.id.settings).setOnClickListener(view -> settingsPage());
        List<String> made = Library.made();
        String last = made.size() > 5 ? made.size() - 4 + " more games" : made.get(made.size() - 1);
        made = made.subList(0, Math.min(4, made.size() - 1));
        ((TextView) findViewById(R.id.made)).setText("Hingeless is made for " + String.join(", ", made) + (made.isEmpty() ? "" : " and ") + last + ".");
        refresh();
        if (shelf.empty()) {
            shelf.focus();
        }
        if (storageGranted()) {
            folders.complete();
        }
        update.look();
    }

    // ---- The library ----

    private void chooseView() {
        String current = prefs.getString(VIEW, Shelf.GRID);
        Rows.show(new AlertDialog.Builder(this).setTitle("Show the games as")
                .setSingleChoiceItems(Shelf.VIEW_NAMES, Arrays.asList(Shelf.VIEWS).indexOf(current), (dialog, which) -> {
                    dialog.dismiss();
                    prefs.edit().putString(VIEW, Shelf.VIEWS[which]).apply();
                    refresh();
                    shelf.focus();
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    // ---- One game's page ----

    private void gamePage(String title) {
        library.choose(title);
        open(new GamePage(this, library, this::play, this::gameTiles));
    }

    private void open(Section opened) {
        page = opened;
        opened.setOnDismissListener(dialog -> {
            page = null;
            options = null;
            refresh();
        });
        opened.show();
    }

    private void gameTiles(Section page) {
        ViewGroup group = Rows.group(page.groups, "");
        options = new Options(this, this::settingsFolder, library::chosen, library.name(library.chosen()) + " only", false);
        options.pages(group);
        page.row(group, "GPU driver", () -> drivers.chooseDriver(library.chosen()), detail -> {
            File driver = drivers.driver(library.chosen());
            detail.setText(driver != null ? driver.getName() : "System driver");
        });

        Page.row(group, "Mods and textures", "Install ZIPs and HD texture packs", this::mods);
        page.row(group, "Saves", () -> section("Saves", storage::savesPage), storage::describePlace);
        page.row(group, "Game files", () -> section("Game files", this::filesPage), detail -> {
            String gone = GAME;
            for (String key : new String[] {UPDATE, DLC}) {
                if (path(key) != null && file(key) == null) {
                    gone = key;
                }
            }
            describe(detail, file(GAME) != null ? gone : GAME, "Game, update and DLC");
        });
        page.row(group, "Cover", this::cover, detail -> detail.setText(LOOK_NAMES[LOOKS.indexOf(library.look(library.chosen()))]));
        Page.row(group, "Home screen shortcut", "Starts this game at once", this::shortcut);
        page.row(group, "Use the shared settings", this::share, detail ->
                detail.setText(differs() ? "This game has its own now" : "It does already"));
    }

    private void section(String title, Consumer<Section> fill) {
        new Section(this, title, library.name(library.chosen()), fill).show();
    }

    private File settingsFolder() {
        return storage.missing() ? null : storage.data();
    }

    private boolean differs() {
        return prefs.contains(library.chosen() + "/" + Drivers.DRIVER) || !storage.missing() && new GameSettings(storage.data(), library.chosen()).own();
    }

    private void share() {
        String title = library.chosen();
        if (!differs()) {
            message("Shared settings", library.name(title) + " uses the settings all games share. They are under the gear in the library.\n\n"
                    + "Anything you change on this page is for this game only.");
        } else if (storage.reachable()) {
            Rows.show(new AlertDialog.Builder(this).setTitle("Use the shared settings?")
                    .setMessage("What you changed for " + library.name(title) + " alone is forgotten, its GPU driver choice too. Saves and mods stay.")
                    .setPositiveButton("Use them", (dialog, which) -> {
                        prefs.edit().remove(title + "/" + Drivers.DRIVER).apply();
                        try {
                            new GameSettings(storage.data(), title).reset();
                        } catch (IOException e) {
                            message("Shared settings", e.getMessage());
                        }
                        refresh();
                    })
                    .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
        }
    }

    private static final List<String> LOOKS = Arrays.asList(Library.LOGO, Library.BOX, Library.OWN_PICTURE, Library.SCENE);
    private static final String[] LOOK_NAMES = {"The game's logo", "Box cover", "Your own picture", "The last scene you played"};
    /** As many as a list still shows at a glance. */
    private static final int COVERS = 15;

    private void cover() {
        String title = library.chosen();
        Rows.show(new AlertDialog.Builder(this).setTitle("Cover")
                .setSingleChoiceItems(new String[] {LOOK_NAMES[0], "Box cover, from the internet…", LOOK_NAMES[2] + "…", LOOK_NAMES[3]},
                        LOOKS.indexOf(library.look(title)), (dialog, which) -> {
                    dialog.dismiss();
                    String look = LOOKS.get(which);
                    if (look.equals(Library.BOX)) {
                        findCover(title, library.names(title));
                    } else if (look.equals(Library.OWN_PICTURE)) {
                        choose("Cover", path -> work("Cover", progress -> {
                            library.setCover(title, path, look);
                            return null;
                        }), "png", "jpg", "jpeg", "webp");
                    } else {
                        library.setLook(title, look);
                        refresh();
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Let the player pick from the covers whose names come closest. */
    private void findCover(String title, String... wanted) {
        List<String> found = new ArrayList<>();
        boolean[] done = {false};
        Work.run(this, "Box cover", status -> {
            status.accept("Looking for covers…");
            found.addAll(BoxArt.rank(BoxArt.names(getCacheDir()), wanted));
            done[0] = true;
            return null;
        }, () -> {
            if (!done[0]) {
                return;
            }
            List<String> best = found.subList(0, Math.min(COVERS, found.size()));
            AlertDialog.Builder builder = new AlertDialog.Builder(this).setTitle(best.isEmpty() ? "No covers found" : "Which cover?")
                    .setNeutralButton("Search", (dialog, which) -> searchCover(title))
                    .setNegativeButton(android.R.string.cancel, null);
            if (!best.isEmpty()) {
                builder.setItems(best.toArray(new String[0]), (dialog, which) -> work("Box cover", progress -> {
                    getCover(title, best.get(which));
                    return null;
                }));
            }
            Rows.show(builder, AlertDialog.BUTTON_NEUTRAL);
        });
    }

    private void searchCover(String title) {
        EditText text = new EditText(this);
        text.setSingleLine();
        text.setText(library.name(title));
        text.setSelectAllOnFocus(true);
        Rows.show(new AlertDialog.Builder(this).setTitle("Search box covers").setView(text)
                .setPositiveButton("Search", (dialog, which) -> findCover(title, text.getText().toString()))
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void getCover(String title, String name) throws IOException {
        File file = File.createTempFile("cover", ".png", getCacheDir());
        try {
            BoxArt.fetch(name, file);
            library.setCover(title, file.getPath(), Library.BOX);
        } finally {
            Files.delete(file);
        }
    }

    /** For every game that shows only its logo. */
    private void allCovers() {
        Work.run(this, "Box covers", status -> {
            List<String> names = BoxArt.names(getCacheDir());
            int found = 0;
            List<String> without = new ArrayList<>();
            for (String title : library.games()) {
                if (library.look(title).equals(Library.LOGO)) {
                    status.accept(library.name(title));
                    List<String> best = BoxArt.rank(names, library.names(title));
                    if (best.isEmpty() || BoxArt.alike(best.get(0), library.names(title)) < BoxArt.SURE) {
                        without.add(library.name(title));
                    } else {
                        getCover(title, best.get(0));
                        found++;
                    }
                }
            }
            return found == 0 && without.isEmpty() ? "Every game has a cover already."
                    : found + (found == 1 ? " cover" : " covers") + " added." + (without.isEmpty() ? "" : "\n\nNone found for " + String.join(", ", without) + ".")
                    + "\n\nA game's page has its logo and other covers.";
        }, this::refresh);
    }

    // ---- What every game shares ----

    private void settingsPage() {
        open(new Section(this, "Settings", "For all games. A game's own page can differ", page -> {
            ViewGroup group = Rows.group(page.groups, "Library");
            page.row(group, "Game folders", () -> folders.folders(Library.GAME_FOLDERS), detail -> folders.describeFolders(detail, Library.GAME_FOLDERS));
            page.row(group, "Update and DLC folders", () -> folders.folders(Library.ADDON_FOLDERS), detail -> folders.describeFolders(detail, Library.ADDON_FOLDERS));
            page.row(group, "Scan now", folders::scan, detail -> detail.setText("Looks for new files"));
            page.row(group, "Files found", folders::foundPage, detail -> detail.setText(folders.counted()));
            Page.row(group, "Box covers for all games", "From the internet, for games without one", this::allCovers);
            page.row(group, "Kits", kits::kitsPage, detail -> {
                long installed = Library.kits().stream().filter(Library.Kit::installed).count();
                detail.setText(Library.made().size() + " games supported" + (installed > 0 ? ", " + installed + " installed by you" : ""));
            });

            options = new Options(this, this::settingsFolder, () -> null, "All games without a choice of their own", false);
            group = Rows.group(page.groups, "Graphics");
            page.row(group, "GPU driver", () -> drivers.chooseDriver(null), detail -> {
                File driver = drivers.driver(null);
                detail.setText(driver != null ? driver.getName() : "System driver");
            });
            options.picture(page, group);
            options.size(group);
            options.buttons(page, Rows.group(page.groups, "Controllers"));
            options.overlayPage(page);
            options.soundPage(page);
            group = Rows.group(page.groups, "Storage");
            page.row(group, "Game data location", storage::chooseLocation, storage::describePlace);
            String last = lastRun();
            Page.row(group, "Last run", last != null ? last : "Nothing yet",
                    () -> message("Last run", (last != null ? last + "\n\n" : "") + "The log is in " + log() + "."));
            update.rows(page, Rows.group(page.groups, "This app"));
        }));
    }

    /** The first question of a new player, and the plus later. */
    private void addGames() {
        Rows.show(new AlertDialog.Builder(this).setTitle("Add games")
                .setItems(new String[] {"A folder, and all games in it", "One game file"}, (dialog, which) -> {
                    if (which == 0) {
                        folders.addFolder(Library.GAME_FOLDERS, () -> { });
                    } else {
                        chooseGame();
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void filesPage(Section page) {
        ViewGroup group = Rows.group(page.groups, library.name(library.chosen()));
        page.row(group, "Game file", this::chooseGame,
                detail -> describe(detail, GAME, "Decrypted .3ds, .cci, .zcci or .cia"));
        page.row(group, "Update", () -> addon("Game update", UPDATE),
                detail -> describe(detail, UPDATE, "Optional decrypted .cia"));
        page.row(group, "DLC", () -> addon("DLC", DLC),
                detail -> describe(detail, DLC, "Optional decrypted .cia"));
        Page.row(group, "Take off the list", "Its saves and mods stay", () -> {
            library.forget(library.chosen());
            page.dismiss();
            refresh();
        });
    }

    void chooseGame() {
        choose("Game file", path -> work("Game file", progress -> {
            String title = library.add(path);
            library.choose(title);
            StringBuilder text = new StringBuilder(library.name(title) + " is ready to play.");
            if (!Library.supported(title)) {
                text.append("\n\nHingeless has no layout for this version yet. It plays with the top screen, and the left trigger shows the bottom one.");
            }
            List<String> others = library.addNeighbours(new File(path));
            if (!others.isEmpty()) {
                text.append("\n\nAlso found in the same folder:");
                others.forEach(other -> text.append("\n").append(library.name(other)));
            }
            return text.toString();
        }), Library.FILES);
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        // Not while the game starts straight away. There is no library then.
        if (focused && shelf != null) {
            refresh();
            if (getCurrentFocus() == null) {
                shelf.focus();
            }
        }
    }

    /** Start plays the highlighted game, X and Y open its page. Which of the two is on top differs between controllers. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int key = event.getKeyCode();
        if (shelf != null && shelf.turn(event)) {
            return true;
        }
        String focused = shelf != null ? shelf.focused() : null;
        boolean opens = key == KeyEvent.KEYCODE_BUTTON_X || key == KeyEvent.KEYCODE_BUTTON_Y || key == KeyEvent.KEYCODE_MENU;
        if (!opens && key != KeyEvent.KEYCODE_BUTTON_START) {
            return super.dispatchKeyEvent(event);
        }
        if (event.getAction() == KeyEvent.ACTION_UP && !event.isCanceled() && focused != null) {
            if (opens) {
                gamePage(focused);
            } else {
                library.choose(focused);
                play();
            }
        }
        return true;
    }

    void refresh() {
        if (shelf == null) {
            return;
        }
        shelf.show(prefs.getString(VIEW, Shelf.GRID));
        if (page != null) {
            page.refresh();
        }
        if (options != null) {
            options.refresh();
        }
        String ready = update.ready();
        TextView newer = findViewById(R.id.update);
        newer.setText("Update to " + ready);
        newer.setVisibility(ready != null ? View.VISIBLE : View.GONE);
        String crash = crash();
        TextView notice = findViewById(R.id.crash);
        notice.setText(crash);
        notice.setVisibility(crash != null ? View.VISIBLE : View.GONE);
    }

    /** Of the chosen game. */
    private String path(String key) {
        return library.path(library.chosen(), key);
    }

    private File file(String key) {
        return library.file(library.chosen(), key);
    }

    private void set(String key, String path) {
        library.set(library.chosen(), key, path);
        refresh();
    }

    private void describe(TextView detail, String key, String empty) {
        String path = path(key);
        boolean missing = path != null && file(key) == null && Environment.isExternalStorageManager();
        detail.setText(path == null ? empty : (missing ? "Missing: " : "") + new File(path).getName());
        detail.setTextColor(getColor(missing ? R.color.warning : R.color.muted));
    }

    void message(String title, String text) {
        Rows.message(this, title, text);
    }

    /** Game files live anywhere on the device, including SD cards. */
    private static boolean storageGranted() {
        return Environment.isExternalStorageManager();
    }

    boolean storageAllowed() {
        if (storageGranted()) {
            return true;
        }
        Rows.show(new AlertDialog.Builder(this).setTitle("Allow file access")
                .setMessage("Hingeless reads your game directly from storage. Turn on \"Allow access to manage all files\", then come back.")
                .setPositiveButton("Open settings", (dialog, which) -> startActivity(new Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:" + getPackageName()))))
                .setNegativeButton(android.R.string.cancel, null));
        return false;
    }

    /** Without extensions the browser picks a folder. */
    void choose(String title, Consumer<String> done, String... extensions) {
        if (storageAllowed()) {
            new Browser(this, title, done, extensions);
        }
    }

    private void addon(String title, String key) {
        if (path(key) == null) {
            choose(title, path -> set(key, path), "cia", "zcia");
            return;
        }
        Rows.show(new AlertDialog.Builder(this).setTitle(title)
                .setItems(new String[] {"Choose another file", "Stop using it"}, (dialog, which) -> {
                    if (which == 0) {
                        choose(title, path -> set(key, path), "cia", "zcia");
                    } else {
                        set(key, null);
                    }
                }));
    }

    /** Copying can take a while on an SD card. Keep it off the main thread. */
    void work(String title, Job job) {
        Work.run(this, title, status -> job.run((done, total) ->
                status.accept(String.format("Copying file %,d of %,d", done, total))), this::refresh);
    }

    private void mods() {
        String title = library.chosen();
        if (path(GAME) == null) {
            message("Mods and textures", "Choose the game's file first.");
        } else if (storageAllowed() && storage.reachable()) {
            new ModsMenu(this, storage.data(), title, library.name(title), false, () -> { }).show();
        }
    }

    // ---- Starting the game ----

    /** What game.rs reads, as names and values in turn. */
    private String[] files() {
        List<String> files = new ArrayList<>(Arrays.asList(
                "title", library.chosen(), "name", library.name(library.chosen()), "data", storage.data().getPath(), "cache", getCacheDir().getPath(),
                // Compiled shaders. Android empties its own cache folder without asking.
                "shaders", new File(getFilesDir(), "shaders").getPath(),
                "libraries", getApplicationInfo().nativeLibraryDir));
        for (String key : new String[] {GAME, UPDATE, DLC}) {
            if (file(key) != null) {
                files.addAll(Arrays.asList(key, file(key).getPath()));
            }
        }
        File driver = drivers.driver(library.chosen());
        if (driver != null) {
            files.addAll(Arrays.asList("driver", Files.library(driver).getPath()));
        }
        return files.toArray(new String[0]);
    }

    private void shortcut() {
        ShortcutManager shortcuts = getSystemService(ShortcutManager.class);
        if (!shortcuts.isRequestPinShortcutSupported()) {
            message("Home screen shortcut", "This device's home screen does not let apps add shortcuts.");
            return;
        }
        String title = library.chosen();
        Bitmap icon = library.icon(title);
        ShortcutInfo shortcut = new ShortcutInfo.Builder(this, "play-" + title)
                .setShortLabel(library.shortName(title))
                .setLongLabel(library.name(title) + " on one screen")
                .setIcon(icon != null ? Icon.createWithBitmap(Bitmap.createScaledBitmap(icon, 192, 192, false))
                        : Icon.createWithResource(this, R.mipmap.ic_launcher))
                .setIntent(new Intent(PLAY, null, this, MainActivity.class).putExtra(TITLE, title))
                .build();
        // From 3comp: one that is there already keeps its place, with today's name and picture.
        if (shortcuts.getPinnedShortcuts().stream().anyMatch(pinned -> pinned.getId().equals(shortcut.getId()))) {
            shortcuts.updateShortcuts(Collections.singletonList(shortcut));
            message("Home screen shortcut", library.name(title) + " is on your home screen already.");
            return;
        }
        // Android asks before it adds the shortcut.
        shortcuts.requestPinShortcut(shortcut, null);
    }

    /** False, after a message or a question, while something is in the way. */
    private boolean play() {
        if (!storageAllowed()) {
            return false;
        }
        if (file(GAME) == null) {
            chooseGame();
            return false;
        }
        if (!storage.reachable()) {
            return false;
        }
        for (String key : new String[] {UPDATE, DLC}) {
            if (path(key) != null && file(key) == null) {
                message("Missing file", path(key));
                return false;
            }
        }
        // The log is a convenience. The game still starts if this fails.
        shared.mkdirs();
        try {
            Files.prepare(storage.data());
            Files.recover(storage.data());
            library.nameQuickSave(storage.data());
            if (Files.hasSaves(storage.data())) {
                Files.backUp(storage.data());
            }
        } catch (IOException e) {
            message("Your saves could not be backed up", "The game was not started.\n\n" + e.getMessage());
            return false;
        }
        prefs.edit().putLong(STARTED, System.currentTimeMillis()).apply();
        // A game that is still open comes back as it was. Two cannot run at once.
        startActivity(new Intent(this, GameActivity.class).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
                .putExtra(GameActivity.FILES, files())
                .putExtra(GameActivity.LOG, log().getPath())
                .putExtra(GameActivity.DRIVER, drivers.driver(library.chosen()) != null ? drivers.driver(library.chosen()).getName() : "System driver"));
        return true;
    }

    private File log() {
        return new File(shared, "log.txt");
    }

    private boolean ran() {
        return prefs.getLong(STARTED, 0) != 0 && Environment.isExternalStorageManager();
    }

    /** Which GPU and driver really ran, or null. */
    private String lastRun() {
        if (!ran()) {
            return null;
        }
        try (BufferedReader in = new BufferedReader(new FileReader(log()))) {
            for (String line; (line = in.readLine()) != null; ) {
                if (line.startsWith("gpu=")) {
                    return line.substring(4);
                }
                int at = line.indexOf("Vulkan on ");
                if (at >= 0) {
                    return line.substring(at + 10).replaceFirst(", the renderer's device too", "").replaceFirst(" \\(0x.*", "");
                }
            }
        } catch (IOException ignored) {
            // No log yet.
        }
        return null;
    }

    /** What went wrong the last time, or null. */
    private String crash() {
        if (!ran()) {
            return null;
        }
        long started = prefs.getLong(STARTED, 0);
        for (ApplicationExitInfo exit : getSystemService(ActivityManager.class)
                .getHistoricalProcessExitReasons(getPackageName(), 0, 4)) {
            int reason = exit.getReason();
            if (exit.getTimestamp() >= started && exit.getProcessName().endsWith(PROCESS)
                    && (reason == ApplicationExitInfo.REASON_CRASH
                    || reason == ApplicationExitInfo.REASON_CRASH_NATIVE
                    || reason == ApplicationExitInfo.REASON_LOW_MEMORY)) {
                return (reason == ApplicationExitInfo.REASON_LOW_MEMORY
                        ? "Android closed the game because memory ran out."
                        : "The game crashed. If this began with a new GPU driver, try another one.")
                        + " Details are in " + shared.getName() + "/" + log().getName() + ".";
            }
        }
        return null;
    }
}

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
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.Settings;
import android.text.format.Formatter;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileReader;
import java.io.IOException;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;
import java.util.function.Predicate;

/** The library. A game starts from it with a tap, and holding a game opens the page with all that belongs to it. */
public final class MainActivity extends Activity {
    private static final String GAME = Library.GAME;
    private static final String UPDATE = Library.UPDATE;
    private static final String DLC = Library.DLC;
    private static final String DRIVER = "driver";
    /** Where game data is, when not in the app's own storage. */
    private static final String DATA = "data";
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

    /** Where games run, see AndroidManifest.xml. */
    private static final List<String> PROCESSES = Arrays.asList(":game", ":smt4");

    private interface Job {
        String run(Files.Progress progress) throws IOException;
    }

    private SharedPreferences prefs;
    private Library library;
    /** How the library shows the games, one of Shelf.VIEWS. */
    private static final String VIEW = "view";
    private Shelf shelf;
    private Update update;
    /** The page that is open, or null. */
    private Section page;
    private Options options;
    private File drivers;
    /** Visible to file managers and over USB. Holds the log and exported saves. */
    private File shared;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        prefs = getSharedPreferences("launcher", MODE_PRIVATE);
        library = new Library(this, prefs);
        update = new Update(this, prefs, this::gameRuns, this::refresh);
        Library.tryKits(data());
        drivers = new File(getFilesDir(), "drivers");
        // From version 0.1.0, which needed a converted copy of the game's code. Now it is made at each start.
        try {
            Files.delete(new File(getFilesDir(), "code"));
        } catch (IOException e) {
            Log.w("Hingeless", e);
        }
        // Up to version 0.6.0 the app was called OneScreen. Saves and exports from then stay where they are.
        File before = new File(Environment.getExternalStorageDirectory(), "OneScreen");
        shared = before.isDirectory() ? before : new File(Environment.getExternalStorageDirectory(), "Hingeless");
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

    private boolean gameRuns() {
        List<ActivityManager.RunningAppProcessInfo> all = getSystemService(ActivityManager.class).getRunningAppProcesses();
        return all != null && all.stream().anyMatch(process -> PROCESSES.stream().anyMatch(process.processName::endsWith));
    }

    /** After a start from the shortcut the game is alone, and the app icon opens this on top of it. */
    private boolean overGame() {
        for (ActivityManager.AppTask task : getSystemService(ActivityManager.class).getAppTasks()) {
            ActivityManager.RecentTaskInfo info = task.getTaskInfo();
            if (info.taskId == getTaskId() && info.baseActivity != null
                    && Arrays.asList(GameActivity.class.getName(), Smt4Activity.class.getName()).contains(info.baseActivity.getClassName())) {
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
        findViewById(R.id.first).setOnClickListener(view -> addFolder(Library.GAME_FOLDERS, () -> { }));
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
            complete();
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
        page.row(group, "GPU driver", () -> chooseDriver(library.chosen()), detail -> {
            File driver = driver(library.chosen());
            detail.setText(driver != null ? driver.getName() : "System driver");
        });

        Page.row(group, "Mods and textures", "Install ZIPs and HD texture packs", this::mods);
        page.row(group, "Saves", () -> section("Saves", this::savesPage), this::describePlace);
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
        return missing() ? null : data();
    }

    private boolean differs() {
        return prefs.contains(library.chosen() + "/" + DRIVER) || !missing() && new GameSettings(data(), library.chosen()).own();
    }

    private void share() {
        String title = library.chosen();
        if (!differs()) {
            message("Shared settings", library.name(title) + " uses the settings all games share. They are under the gear in the library.\n\n"
                    + "Anything you change on this page is for this game only.");
        } else if (reachable()) {
            Rows.show(new AlertDialog.Builder(this).setTitle("Use the shared settings?")
                    .setMessage("What you changed for " + library.name(title) + " alone is forgotten, its GPU driver choice too. Saves and mods stay.")
                    .setPositiveButton("Use them", (dialog, which) -> {
                        prefs.edit().remove(title + "/" + DRIVER).apply();
                        try {
                            new GameSettings(data(), title).reset();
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
            page.row(group, "Game folders", () -> folders(Library.GAME_FOLDERS), detail -> describeFolders(detail, Library.GAME_FOLDERS));
            page.row(group, "Update and DLC folders", () -> folders(Library.ADDON_FOLDERS), detail -> describeFolders(detail, Library.ADDON_FOLDERS));
            page.row(group, "Scan now", this::scan, detail -> detail.setText("Looks for new files"));
            page.row(group, "Files found", this::foundPage, detail -> detail.setText(counted()));
            Page.row(group, "Box covers for all games", "From the internet, for games without one", this::allCovers);
            page.row(group, "Kits", this::kitsPage, detail -> {
                long installed = Library.kits().stream().filter(Library.Kit::installed).count();
                detail.setText(Library.made().size() + " games supported" + (installed > 0 ? ", " + installed + " installed by you" : ""));
            });

            options = new Options(this, this::settingsFolder, () -> null, "All games without a choice of their own", false);
            group = Rows.group(page.groups, "Graphics");
            page.row(group, "GPU driver", () -> chooseDriver(null), detail -> {
                File driver = driver(null);
                detail.setText(driver != null ? driver.getName() : "System driver");
            });
            options.picture(page, group);
            options.size(group);
            options.buttons(page, Rows.group(page.groups, "Controllers"));
            options.overlayPage(page);
            options.soundPage(page);
            group = Rows.group(page.groups, "Storage");
            page.row(group, "Game data location", this::chooseLocation, this::describePlace);
            String last = lastRun();
            Page.row(group, "Last run", last != null ? last : "Nothing yet",
                    () -> message("Last run", (last != null ? last + "\n\n" : "") + "The log is in " + log() + "."));
            update.rows(page, Rows.group(page.groups, "This app"));
        }));
    }

    // ---- Folders with games ----

    private void describeFolders(TextView detail, String kind) {
        List<String> folders = library.folders(kind);
        boolean gone = Environment.isExternalStorageManager() && folders.stream().anyMatch(folder -> !new File(folder).isDirectory());
        detail.setText((gone ? "Missing: " : "") + (folders.isEmpty() ? "None yet" : folders.size() == 1 ? folders.get(0) : folders.size() + " folders"));
        detail.setTextColor(getColor(gone ? R.color.warning : R.color.muted));
    }

    private void folders(String kind) {
        if (library.folders(kind).isEmpty()) {
            addFolder(kind, () -> { });
            return;
        }
        boolean games = kind.equals(Library.GAME_FOLDERS);
        new Section(this, games ? "Game folders" : "Update and DLC folders", "Folders inside them count too", page -> {
            ViewGroup group = Rows.group(page.groups, "Folders");
            for (String folder : library.folders(kind)) {
                Page.row(group, folder, new File(folder).isDirectory() ? "Choose to stop using it" : "Missing. Is its SD card in?",
                        () -> Rows.show(new AlertDialog.Builder(this).setTitle("Stop using this folder?")
                                .setMessage(folder + "\n\nThe files in it stay, and so do games already in the library.")
                                .setPositiveButton("Stop using it", (dialog, which) -> {
                                    List<String> left = library.folders(kind);
                                    left.remove(folder);
                                    library.setFolders(kind, left);
                                    page.refill();
                                    refresh();
                                })
                                .setNegativeButton(android.R.string.cancel, null)));
            }
            Page.row(group, "Add another folder", games ? "Games, on any storage" : "Matched to their games by themselves",
                    () -> addFolder(kind, page::refill));
        }).show();
    }

    private void addFolder(String kind, Runnable after) {
        choose(kind.equals(Library.GAME_FOLDERS) ? "Folder with games" : "Folder with updates and DLC", path -> {
            List<String> folders = library.folders(kind);
            if (!folders.contains(path)) {
                folders.add(path);
                library.setFolders(kind, folders);
            }
            after.run();
            scan();
        });
    }

    /** Look through the folders, then show what is in them. */
    private void scan() {
        if (library.folders(Library.GAME_FOLDERS).isEmpty() && library.folders(Library.ADDON_FOLDERS).isEmpty()) {
            folders(Library.GAME_FOLDERS);
        } else if (storageAllowed()) {
            Work.run(this, "Scanning your folders", status -> {
                library.scan(data(), status);
                return null;
            }, () -> {
                refresh();
                foundPage();
            });
        }
    }

    private String counted() {
        int supported = 0;
        List<Library.Found> files = library.lastScan();
        for (Library.Found file : files) {
            supported += file.kind().equals(GAME) && file.layout() ? 1 : 0;
        }
        return files.isEmpty() ? "Nothing yet" : supported + " supported, " + (files.size() - supported) + " other";
    }

    private void foundPage() {
        List<Library.Found> files = library.lastScan();
        if (files.isEmpty()) {
            message("Files found", "There are no .3ds, .cci, .cxi, .cia or .zcci files in your folders.");
            return;
        }
        new Section(this, "Files found", counted(), page -> {
            found(page, "Supported", file -> file.kind().equals(GAME) && file.layout());
            found(page, "Updates and DLC", file -> file.kind().equals(UPDATE) || file.kind().equals(DLC));
            found(page, "Not supported yet", file -> file.kind().equals(GAME) && !file.layout());
            found(page, "Cannot be read", file -> file.kind().isEmpty());
        }).show();
    }

    private void found(Section page, String title, Predicate<Library.Found> which) {
        ViewGroup group = null;
        for (Library.Found file : library.lastScan()) {
            if (which.test(file)) {
                group = group != null ? group : Rows.group(page.groups, title);
                boolean addon = file.kind().equals(UPDATE) || file.kind().equals(DLC);
                String of = library.games().contains(file.title()) ? library.name(file.title()) : "a game you have not added";
                page.row(group, addon ? (file.kind().equals(DLC) ? "DLC" : "Update") + " for " + of : file.name(),
                        () -> use(page, file), detail -> detail.setText(state(file)));
            }
        }
    }

    private String state(Library.Found file) {
        String name = new File(file.path).getName();
        if (file.kind().isEmpty()) {
            return file.error();
        }
        if (file.path.equals(library.path(file.title(), file.kind()))) {
            return "In use  ·  " + name;
        }
        return (file.kind().equals(UPDATE) && !file.fits() ? "Not used, the layout needs the game without it" : file.layout() ? "Not used" : "")
                + (file.kind().equals(UPDATE) && !file.fits() || file.layout() ? "  ·  " : "") + name;
    }

    /** What a press on a found file does. */
    private void use(Section page, Library.Found file) {
        String kind = file.kind();
        boolean addon = kind.equals(UPDATE) || kind.equals(DLC);
        if (kind.isEmpty()) {
            message(file.name(), file.error() + "\n\nGames have to be decrypted copies.\n\n" + file.path);
        } else if (addon && !library.games().contains(file.title())) {
            message(file.name(), "Its game is not in the library.\n\n" + file.path);
        } else if (file.path.equals(library.path(file.title(), kind))) {
            message(addon ? library.name(file.title()) : file.name(), "In use:\n" + file.path);
        } else {
            String about = addon ? kind.equals(UPDATE) && !file.fits() ? "The one-screen layout is made for the game without this update. With it, the picture may be 5:3 and have the glow again." : ""
                    : file.layout() ? "" : "Hingeless has no layout for this game yet, and it was not tested. It shows the top screen, and the left trigger shows the bottom one.";
            Rows.show(new AlertDialog.Builder(this).setTitle(addon ? "Use this file?" : file.layout() ? "Use this file for the game?" : "Add it anyway?")
                    .setMessage((about.isEmpty() ? "" : about + "\n\n") + file.path)
                    .setPositiveButton(addon || file.layout() ? "Use it" : "Add it", (dialog, which) -> {
                        if (addon) {
                            library.set(file.title(), kind, file.path);
                            page.refresh();
                        } else {
                            work("Game file", progress -> {
                                library.add(file.path);
                                return null;
                            });
                        }
                    })
                    .setNegativeButton(android.R.string.cancel, null));
        }
    }

    // ---- Kits, which make games play on one screen ----

    private void kitsPage() {
        new Section(this, "Kits", "A kit puts one game on one screen. It has no game in it", page -> {
            ViewGroup group = Rows.group(page.groups, "Add a game");
            Page.row(group, "Install a kit", "A .toml file, such as one from Hingeless's project page", () -> pickKit(page));
            List<Library.Kit> all = Library.kits();
            if (all.stream().anyMatch(Library.Kit::installed)) {
                group = Rows.group(page.groups, "Installed by you");
                for (Library.Kit kit : all) {
                    if (kit.installed()) {
                        Page.row(group, kit.error.isEmpty() ? kit.name : kit.file,
                                kit.error.isEmpty() ? about(kit) : "Not used: " + kit.error, () -> removeKit(page, kit));
                    }
                }
            }
            group = Rows.group(page.groups, "Built in");
            for (Library.Kit kit : all) {
                if (!kit.installed()) {
                    boolean used = kit.titles.stream().anyMatch(title -> Library.kit(title) == kit);
                    Page.row(group, kit.name, used ? about(kit) : "Not used, the one you installed goes first",
                            () -> message(kit.name, "By " + kit.author + ", version " + kit.version + "\n\nFor title ID " + String.join(", ", kit.titles)));
                }
            }
            Page.row(group, Smt4.NAME, "Has an engine of its own, not a kit",
                    () -> message(Smt4.NAME, "Masakado's engine draws this game's interface anew. A kit cannot do that yet."));
        }).show();
    }

    private static String about(Library.Kit kit) {
        return "By " + kit.author + "  ·  version " + kit.version;
    }

    private void pickKit(Section page) {
        choose("Kit", path -> {
            Library.Kit kit;
            try {
                kit = new Library.Kit((JSONObject) Native.ask("check_kit", "path", path));
            } catch (IOException e) {
                message("This kit cannot be used", e.getMessage());
                return;
            }
            Library.Kit now = Library.kit(kit.titles.get(0));
            Rows.show(new AlertDialog.Builder(this).setTitle("Install the kit for " + kit.name + "?")
                    .setMessage("By " + kit.author + ", version " + kit.version
                            + (now != null ? "\n\nIt goes before the one there is now, by " + now.author + ", version " + now.version + "." : "")
                            + "\n\nA kit can change how its game runs, but not the other games or your files.")
                    .setPositiveButton("Install", (dialog, which) -> changeKits(page, "Install a kit", "install_kit", "path", path))
                    .setNegativeButton(android.R.string.cancel, null));
        }, "toml");
    }

    private void removeKit(Section page, Library.Kit kit) {
        String name = kit.error.isEmpty() ? kit.name : kit.file;
        Rows.show(new AlertDialog.Builder(this).setTitle(name)
                .setMessage((kit.error.isEmpty() ? about(kit) + "\n\nFor title ID " + String.join(", ", kit.titles) : kit.error)
                        + "\n\nWithout it, the game goes back to the built-in kit if there is one. The game and its saves stay.")
                .setPositiveButton("Remove", (dialog, which) -> changeKits(page, "Remove a kit", "remove_kit", "name", kit.file))
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Then look at the folders again, as a new kit may have its game waiting there. */
    private void changeKits(Section page, String heading, String operation, String key, String value) {
        if (missing()) {
            message("Game data is missing", "Insert the SD card it is on, or choose another location under Saves and storage.");
            return;
        }
        Work.run(this, heading, status -> {
            Native.ask(operation, "data", data().getPath(), key, value);
            Library.loadKits(data());
            library.forgetScan();
            List<String> added = library.folders(Library.GAME_FOLDERS).isEmpty() ? new ArrayList<>() : library.scan(data(), status);
            return added.isEmpty() ? null : "Added to your library:\n" + String.join("\n", added);
        }, () -> {
            page.refill();
            refresh();
        });
    }

    /** The first question of a new player, and the plus later. */
    private void addGames() {
        Rows.show(new AlertDialog.Builder(this).setTitle("Add games")
                .setItems(new String[] {"A folder, and all games in it", "One game file"}, (dialog, which) -> {
                    if (which == 0) {
                        addFolder(Library.GAME_FOLDERS, () -> { });
                    } else {
                        chooseGame();
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Fill in what an earlier version did not ask of a game's file, and look for new files. */
    private void complete() {
        List<String> incomplete = new ArrayList<>();
        for (String title : library.games()) {
            if (library.incomplete(title)) {
                incomplete.add(library.path(title, GAME));
            }
        }
        boolean folders = !library.folders(Library.GAME_FOLDERS).isEmpty() || !library.folders(Library.ADDON_FOLDERS).isEmpty();
        if (!incomplete.isEmpty() || folders) {
            new Thread(() -> {
                for (String path : incomplete) {
                    try {
                        library.add(path);
                    } catch (IOException e) {
                        Log.w("Hingeless", e);
                    }
                }
                try {
                    if (folders) {
                        library.scan(data(), status -> { });
                    }
                } catch (IOException e) {
                    Log.w("Hingeless", e);
                }
                runOnUiThread(this::refresh);
            }).start();
        }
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

    private void savesPage(Section page) {
        ViewGroup group = Rows.group(page.groups, library.name(library.chosen()));
        Page.row(group, "Save backups", "Made at each start. Go back to an earlier one", this::backups);
        Page.row(group, "Export saves", "To the " + shared.getName() + " folder on this device", this::exportSaves);
        Page.row(group, "Import saves", "From Hingeless, 3comp or Citra ZIP", this::importSaves);
        page.row(group, "Save folder", () -> Rows.show(new AlertDialog.Builder(this).setTitle("Save folder")
                .setMessage(saveFolder() + "\n\nAll games keep their data in the same place.")
                .setPositiveButton(android.R.string.ok, null)
                .setNeutralButton("Change the place", (dialog, which) -> chooseLocation())), detail -> detail.setText(saveFolder().getPath()));
    }

    private boolean smt4() {
        return library.chosen().equals(Smt4.TITLE);
    }

    /** Where the chosen game's saves and mods are. */
    private File home() {
        return smt4() ? Smt4.home(data()) : data();
    }

    /** SMT IV's engine for its mods and backups, or null after a message. */
    private Smt4 engine() {
        try {
            Smt4.load(this);
            Smt4.configure(data());
            return new Smt4(Smt4.arguments(data(), Arrays.asList(files())), false);
        } catch (IOException e) {
            message(library.name(Smt4.TITLE), e.getMessage());
            return null;
        }
    }

    private File saveFolder() {
        return new File(home(), "user/savedata/" + library.chosen());
    }

    private void chooseGame() {
        choose("Game file", path -> work("Game file", progress -> {
            String title = library.add(path);
            library.choose(title);
            StringBuilder text = new StringBuilder(library.name(title) + " is ready to play.");
            if (!library.hasLayout(title)) {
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

    private void refresh() {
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

    /** For one game, or for all with null. Without a name it is the system's own driver. */
    private void setDriver(String title, String name) {
        prefs.edit().putString(title != null ? title + "/" + DRIVER : DRIVER, name != null ? name : "").apply();
        refresh();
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

    private void describePlace(TextView detail) {
        detail.setText((missing() ? "Missing: " : "") + place());
        detail.setTextColor(getColor(missing() ? R.color.warning : R.color.muted));
    }

    /** What a game uses, or what all share with null. */
    private File driver(String title) {
        String shared = prefs.getString(DRIVER, "");
        String name = title != null ? prefs.getString(title + "/" + DRIVER, shared) : shared;
        File driver = !name.isEmpty() ? new File(drivers, name) : null;
        return driver != null && Files.library(driver) != null ? driver : null;
    }

    private void message(String title, String text) {
        Rows.message(this, title, text);
    }

    /** Game files live anywhere on the device, including SD cards. */
    private static boolean storageGranted() {
        return Environment.isExternalStorageManager();
    }

    private boolean storageAllowed() {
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

    private List<File> removable() {
        List<File> found = new ArrayList<>();
        for (StorageVolume volume : getSystemService(StorageManager.class).getStorageVolumes()) {
            if (volume.isRemovable() && volume.getDirectory() != null
                    && Environment.MEDIA_MOUNTED.equals(volume.getState())) {
                found.add(volume.getDirectory());
            }
        }
        return found;
    }

    /** Without extensions the browser picks a folder. */
    private void choose(String title, Consumer<String> done, String... extensions) {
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

    // ---- GPU drivers ----

    private void chooseDriver(String title) {
        List<String> names = new ArrayList<>();
        File[] installed = drivers.listFiles(f -> f.isDirectory() && !f.isHidden());
        if (installed != null) {
            Arrays.sort(installed);
            for (File driver : installed) {
                names.add(driver.getName());
            }
        }
        File current = driver(title);
        File shared = driver(null);
        boolean own = title == null || prefs.contains(title + "/" + DRIVER);
        List<String> labels = new ArrayList<>(names);
        labels.add(0, "System driver");
        // A game can also leave it to the settings all games share.
        int before = title != null ? 2 : 1;
        if (title != null) {
            labels.add(0, "Shared setting (" + (shared != null ? shared.getName() : "system driver") + ")");
        }
        int checked = !own ? 0 : current != null ? names.indexOf(current.getName()) + before : before - 1;
        AlertDialog.Builder dialog = new AlertDialog.Builder(this).setTitle("GPU driver")
                .setSingleChoiceItems(labels.toArray(new String[0]), checked, (chosen, which) -> {
                    chosen.dismiss();
                    if (which < before - 1) {
                        prefs.edit().remove(title + "/" + DRIVER).apply();
                        refresh();
                    } else {
                        setDriver(title, which < before ? null : names.get(which - before));
                    }
                })
                .setPositiveButton("Install ZIP", (chosen, which) -> choose("Turnip or Adreno driver ZIP",
                        path -> work("GPU driver", progress -> {
                            String name = Files.installDriver(new File(path), drivers);
                            prefs.edit().putString(title != null ? title + "/" + DRIVER : DRIVER, name).apply();
                            return "Installed and selected " + name + (title != null ? " for " + library.name(title) : " for all games");
                        }), "zip"))
                .setNegativeButton(android.R.string.cancel, null);
        if (current != null) {
            dialog.setNeutralButton("Delete current", (chosen, which) -> work("GPU driver", progress -> {
                Files.delete(current);
                return "Deleted " + current.getName() + ". Games that used it go back to the system driver.";
            }));
        }
        Rows.show(dialog);
    }

    // ---- Where saves, mods and settings live ----

    private File data() {
        String path = prefs.getString(DATA, null);
        return path != null ? new File(path) : new File(getFilesDir(), "data");
    }

    /** A removed SD card, or a folder deleted by hand. Never replace it with an empty one. */
    private boolean missing() {
        return prefs.getString(DATA, null) != null && Environment.isExternalStorageManager() && !data().isDirectory();
    }

    private String place() {
        return prefs.getString(DATA, null) == null ? "App storage" : Browser.location(this, data());
    }

    private static boolean hasData(File folder) {
        String[] names = folder.list();
        return names != null && names.length != 0;
    }

    private void chooseLocation() {
        List<String> labels = new ArrayList<>();
        List<File> parents = new ArrayList<>();
        labels.add("App storage");
        parents.add(null);
        for (File volume : removable()) {
            labels.add(Browser.name(this, volume));
            parents.add(volume);
        }
        labels.add("Choose a folder…");
        String current = prefs.getString(DATA, null);
        int checked = current == null ? 0 : labels.size() - 1;
        for (int i = 1; i < parents.size(); i++) {
            if (inside(parents.get(i)).getPath().equals(current)) {
                checked = i;
            }
        }
        int selected = checked;
        Rows.show(new AlertDialog.Builder(this).setTitle("Game data location")
                .setSingleChoiceItems(labels.toArray(new String[0]), checked, (dialog, which) -> {
                    dialog.dismiss();
                    if (which == labels.size() - 1) {
                        choose("Game data location", path -> relocate(inside(new File(path))));
                    } else if (which != selected) {
                        File parent = parents.get(which);
                        relocate(parent != null ? inside(parent) : null);
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Keep to one recognizable folder, also when that folder itself is chosen. */
    private File inside(File parent) {
        return new File(parent.getName().equals(shared.getName()) ? parent : new File(parent, shared.getName()), "data");
    }

    /** Null stands for the app's own storage. */
    private void relocate(File target) {
        if (!storageAllowed()) {
            return;
        }
        File from = data();
        File to = target != null ? target : new File(getFilesDir(), "data");
        if (from.equals(to)) {
            return;
        }
        if (to.toPath().startsWith(from.toPath())) {
            message("Game data location", "Choose a folder outside the current one.");
            return;
        }
        String place = target != null ? Browser.location(this, target) : "app storage";
        boolean leave = hasData(to) || !hasData(from);
        String question;
        if (hasData(to)) {
            question = "There are already saves, mods or settings in " + place + ". Hingeless will use those. "
                    + (missing() ? "The current ones cannot be reached." : "The current ones stay where they are.");
        } else if (missing()) {
            question = "Your current saves, mods and settings cannot be reached, so nothing is moved. Hingeless starts fresh in " + place + ".";
        } else if (leave) {
            question = "Hingeless will keep saves, mods and settings in " + place + ".";
        } else {
            question = "Move saves, mods and settings (" + Formatter.formatShortFileSize(this, Files.size(from)) + ") to " + place + "?";
        }
        if (target == null) {
            question += "\n\nUninstalling Hingeless deletes app storage.";
        }
        Rows.show(new AlertDialog.Builder(this).setTitle("Game data location").setMessage(question)
                .setPositiveButton(leave ? "Use this location" : "Move", (dialog, which) -> work("Game data location", progress -> {
                    if (leave) {
                        Files.prepare(to);
                    } else {
                        Files.copyFolder(from, to, progress);
                    }
                    if (!prefs.edit().putString(DATA, target != null ? target.getPath() : null).commit()) {
                        throw new IOException("Cannot save this choice. Nothing was changed.");
                    }
                    if (!leave) {
                        Files.delete(from);
                    }
                    return "Hingeless now keeps saves, mods and settings in " + place + ".";
                }))
                .setNegativeButton(android.R.string.cancel, null));
    }

    // ---- Saves ----

    private void exportSaves() {
        if (reachable() && storageAllowed()) {
            String stamp = new SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(new Date());
            String title = library.chosen();
            File archive = new File(shared, library.shortName(title).replaceAll("[^A-Za-z0-9]+", "-") + "-saves-" + stamp + ".zip");
            work("Export saves", progress -> {
                Files.recover(home());
                Files.exportSaves(new File(home(), "user"), archive, library.saves(title));
                return "Saved to " + archive;
            });
        }
    }

    private void importSaves() {
        if (!reachable() || smt4() && engine() == null) {
            return;
        }
        String which = smt4() ? "Both save slots are replaced by the ones in\n%s" : "Each game in\n%s\ngets its saves from there. Games that are not in it keep theirs.";
        choose("Saves ZIP", path -> Rows.show(new AlertDialog.Builder(this).setTitle("Replace your saves?")
                .setMessage(String.format(which, path) + "\n\nThe current saves are kept under Save backups.")
                .setPositiveButton("Replace", (dialog, button) -> work("Import saves", progress -> {
                    if (smt4()) {
                        Files.recover(home());
                        if (Files.hasSaves(home())) {
                            new Smt4(Smt4.arguments(data(), Arrays.asList(files())), false).call("backup");
                        }
                        Files.importSaves(new File(path), home(), library.saves(Smt4.TITLE));
                    } else {
                        Files.replaceSaves(new File(path), data(), null);
                    }
                    return "Imported. Start the game to load them.";
                }))
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE), "zip");
    }

    /** Copying can take a while on an SD card. Keep it off the main thread. */
    private void work(String title, Job job) {
        Work.run(this, title, status -> job.run((done, total) ->
                status.accept(String.format("Copying file %,d of %,d", done, total))), this::refresh);
    }

    // ---- Mods and backups ----

    private void mods() {
        String title = library.chosen();
        if (path(GAME) == null) {
            message("Mods and textures", "Choose the game's file first.");
        } else if (storageAllowed() && reachable()) {
            if (!smt4()) {
                new ModsMenu(this, data(), title, library.name(title), false, () -> { }).show();
                return;
            }
            Smt4 engine = engine();
            if (engine != null) {
                new Smt4Mods(this, engine, must -> { }).show();
            }
        }
    }

    private void backups() {
        if (storageAllowed() && reachable()) {
            if (!smt4()) {
                new BackupsMenu(this, data(), library.name(library.chosen()), library.saves(library.chosen())).show();
                return;
            }
            Smt4 engine = engine();
            if (engine != null) {
                new Smt4Backups(this, engine, () -> { }).show();
            }
        }
    }

    // ---- Starting the game ----

    /** False, after a message, while the card with the game's data is out. */
    private boolean reachable() {
        if (missing()) {
            message("Game data is missing", Browser.location(this, data()) + " cannot be reached. Insert the SD card it is on, or choose "
                    + "another location in the settings.");
        }
        return !missing();
    }

    /** What game.rs reads, as names and values in turn. */
    private String[] files() {
        List<String> files = new ArrayList<>(Arrays.asList(
                "title", library.chosen(), "name", library.name(library.chosen()), "data", data().getPath(), "cache", getCacheDir().getPath(),
                // Compiled shaders. Android empties its own cache folder without asking.
                "shaders", new File(getFilesDir(), "shaders").getPath(),
                "libraries", getApplicationInfo().nativeLibraryDir));
        for (String key : new String[] {GAME, UPDATE, DLC}) {
            if (file(key) != null) {
                files.addAll(Arrays.asList(key, file(key).getPath()));
            }
        }
        File driver = driver(library.chosen());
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
        if (!reachable()) {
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
            Files.prepare(data());
            Files.recover(data());
            library.nameQuickSave(data());
            if (smt4()) {
                // Its engine makes the backup.
                Files.prepare(home());
                Files.recover(home());
            } else if (Files.hasSaves(data())) {
                Files.backUp(data());
            }
        } catch (IOException e) {
            message("Your saves could not be backed up", "The game was not started.\n\n" + e.getMessage());
            return false;
        }
        prefs.edit().putLong(STARTED, System.currentTimeMillis()).apply();
        // A game that is still open comes back as it was. Two cannot run at once.
        startActivity(new Intent(this, screen()).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
                .putExtra(GameActivity.FILES, files())
                .putExtra(GameActivity.LOG, log().getPath())
                .putExtra(GameActivity.DRIVER, driver(library.chosen()) != null ? driver(library.chosen()).getName() : "System driver"));
        return true;
    }

    /** Where to send a start. The screen of a game that is still open asks about it. */
    private Class<?> screen() {
        List<ActivityManager.RunningAppProcessInfo> all = getSystemService(ActivityManager.class).getRunningAppProcesses();
        for (ActivityManager.RunningAppProcessInfo process : all != null ? all : new ArrayList<ActivityManager.RunningAppProcessInfo>()) {
            if (process.processName.endsWith(PROCESSES.get(0))) {
                return GameActivity.class;
            }
            if (process.processName.endsWith(PROCESSES.get(1))) {
                return Smt4Activity.class;
            }
        }
        return smt4() ? Smt4Activity.class : GameActivity.class;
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
            if (exit.getTimestamp() >= started && PROCESSES.stream().anyMatch(exit.getProcessName()::endsWith)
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

package app.onescreen;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.os.Handler;
import android.text.format.DateUtils;
import android.util.Log;
import android.view.PixelCopy;
import android.view.SurfaceView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.function.Consumer;

/** The games, which of them is chosen, and each one's files. A game goes by its title ID. */
final class Library {
    /** What a game has of its own. */
    static final String GAME = "game";
    static final String UPDATE = "update";
    static final String DLC = "dlc";
    private static final String NAME = "name";
    private static final String EXTRA = "extra";
    /** Whether its icon and logo were looked for. */
    private static final String ART = "art";
    /** What stands for the game in the library, one of the four below it. */
    private static final String LOOK = "look";
    static final String LOGO = "logo";
    static final String BOX = "box";
    static final String OWN_PICTURE = "own";
    static final String SCENE = "scene";
    private static final String[] OWN = {GAME, UPDATE, DLC, NAME, "layout", EXTRA, ART};
    /** How wide the scenes are kept, in pixels. */
    static final int SCENE_WIDTH = 960;
    /** Raise it when "identify" answers differently, so that files are read again. */
    private static final String SCAN = "4";
    /** The chosen game. */
    private static final String TITLE = "title";
    /** The game whose quick save has no name of its own yet. */
    private static final String OLD = "old";
    static final String[] FILES = {"3ds", "cci", "cxi", "cia", "zcci", "zcxi", "zcia"};
    /** What makes games play on one screen, see docs/making-a-kit.md. The first for a game is the one it uses. */
    private static List<Kit> kits = new ArrayList<>();

    static final class Kit {
        final String name;
        final String author;
        final int version;
        /** In the kits folder, or an empty text for one that came with the app. */
        final String file;
        /** Why it cannot be used, or an empty text. */
        final String error;
        final List<String> titles = new ArrayList<>();
        /** Which settings its games have. */
        final boolean wide;
        final boolean glow;
        final boolean smooth;

        Kit(JSONObject about) {
            name = about.optString("name");
            author = about.optString("author");
            version = about.optInt("version");
            file = about.isNull("file") ? "" : about.optString("file");
            error = about.optString("error");
            JSONArray ids = about.optJSONArray("titles");
            for (int i = 0; ids != null && i < ids.length(); i++) {
                titles.add(ids.optString(i));
            }
            wide = about.optBoolean("wide");
            glow = about.optBoolean("glow");
            smooth = about.optBoolean("smooth");
        }

        boolean installed() {
            return !file.isEmpty();
        }
    }

    /** Read the kits again. Quick, there is nothing but small text files. */
    static void loadKits(File data) throws IOException {
        JSONArray answer = (JSONArray) Native.ask("kits", "data", data.getPath());
        List<Kit> found = new ArrayList<>();
        for (int i = 0; i < answer.length(); i++) {
            found.add(new Kit(answer.optJSONObject(i)));
        }
        kits = found;
    }

    /** The same, but a failure only leaves the games without their kits. */
    static void tryKits(File data) {
        try {
            loadKits(data);
        } catch (IOException e) {
            Log.w("Hingeless", e);
        }
    }

    static List<Kit> kits() {
        return kits;
    }

    /** The kit a game uses, or null. */
    static Kit kit(String title) {
        for (Kit kit : kits) {
            if (kit.titles.contains(title)) {
                return kit;
            }
        }
        return null;
    }

    /** Whether it plays on one screen: with a kit, or with the engine that is made for it. */
    static boolean supported(String title) {
        return Smt4.TITLE.equals(title) || kit(title) != null;
    }

    /** Folders to look through, one path on each line. */
    static final String GAME_FOLDERS = "folders/games";
    static final String ADDON_FOLDERS = "folders/addons";
    /** Folders inside folders, so that a loop of links ends. */
    private static final int DEPTH = 8;
    /** Enough for any folder of games, without reading through a whole collection. */
    private static final int LOOK_AT = 60;

    private final SharedPreferences prefs;
    private final File icons;
    private final File folder;
    /** By file and when it was written. */
    private final Map<String, Bitmap> pictures = new HashMap<>();

    Library(Context context, SharedPreferences prefs) {
        this.prefs = prefs;
        folder = context.getFilesDir();
        icons = new File(folder, "icons");
        // Before version 0.3.0 there was one game, whose settings had no title ID in front.
        String title = prefs.getString(TITLE, null);
        if (prefs.contains(GAME)) {
            SharedPreferences.Editor edit = prefs.edit();
            if (title != null) {
                for (String key : new String[] {GAME, UPDATE, DLC, NAME}) {
                    edit.putString(title + "/" + key, prefs.getString(key, null));
                }
                edit.putString(OLD, title);
            }
            for (String key : OWN) {
                edit.remove(key);
            }
            edit.commit();
        }
    }

    private static String known(String title) {
        Kit kit = kit(title);
        return Smt4.TITLE.equals(title) ? Smt4.NAME : kit != null ? kit.name : null;
    }

    /** The games that were added. The last one played comes first. */
    List<String> games() {
        List<String> games = new ArrayList<>();
        for (String key : new TreeSet<>(prefs.getAll().keySet())) {
            String title = key.substring(0, Math.max(0, key.indexOf('/')));
            if (key.endsWith("/" + GAME) && path(title, GAME) != null && !games.contains(title)) {
                games.add(title);
            }
        }
        games.sort(Comparator.comparingLong(title -> -new File(folder, "played/" + title).lastModified()));
        return games;
    }

    /** The names of the games that play on one screen. */
    static List<String> made() {
        Set<String> names = new LinkedHashSet<>();
        for (Kit kit : kits) {
            if (kit.error.isEmpty()) {
                names.add(kit.name);
            }
        }
        names.add(Smt4.NAME);
        return new ArrayList<>(names);
    }

    /** The game that plays without another choice. There may be none yet. */
    String chosen() {
        String title = prefs.getString(TITLE, null);
        List<String> games = games();
        return title != null && games.contains(title) ? title : games.isEmpty() ? Smt4.TITLE : games.get(0);
    }

    void choose(String title) {
        prefs.edit().putString(TITLE, title).apply();
    }

    String name(String title) {
        String name = known(title);
        return name != null ? name : prefs.getString(title + "/" + NAME, title);
    }

    /** Without the words all of them begin with. */
    String shortName(String title) {
        return name(title).replaceFirst("^Fire Emblem:? ", "");
    }

    boolean hasLayout(String title) {
        return supported(title);
    }

    /** What was chosen, whether or not it is still there. */
    String path(String title, String key) {
        String path = prefs.getString(title + "/" + key, null);
        return path != null && !path.isEmpty() ? path : null;
    }

    /** Whether the player said no to this file, so that a scan does not bring it back. */
    private boolean refused(String title, String key) {
        return "".equals(prefs.getString(title + "/" + key, null));
    }

    File file(String title, String key) {
        String path = path(title, key);
        return path != null && new File(path).isFile() ? new File(path) : null;
    }

    /** Null stops using a file. */
    void set(String title, String key, String path) {
        prefs.edit().putString(title + "/" + key, path != null ? path : "").apply();
    }

    /** Take the game off the list. Its saves and mods stay. */
    void forget(String title) {
        SharedPreferences.Editor edit = prefs.edit();
        for (String key : OWN) {
            edit.remove(title + "/" + key);
        }
        edit.putString(title + "/" + GAME, "").apply();
    }

    /** The folders its saves are in. */
    Set<String> saves(String title) {
        Set<String> saves = new TreeSet<>(Arrays.asList(title));
        String extra = prefs.getString(title + "/" + EXTRA, null);
        if (extra != null && !extra.matches("0*")) {
            saves.add(extra);
        }
        return saves;
    }

    // ---- What it looks like ----

    private Bitmap read(File file) {
        if (!file.isFile()) {
            return null;
        }
        String key = file.getPath() + "@" + file.lastModified();
        if (!pictures.containsKey(key)) {
            pictures.keySet().removeIf(old -> old.startsWith(file.getPath() + "@"));
            pictures.put(key, BitmapFactory.decodeFile(file.getPath()));
        }
        return pictures.get(key);
    }

    /** From the game's own file, or null. */
    Bitmap icon(String title) {
        return read(new File(icons, title + ".png"));
    }

    /** From the game's own file, or null. */
    Bitmap logo(String title) {
        return read(new File(folder, "logos/" + title + ".png"));
    }

    private File cover(String title) {
        return new File(folder, "covers/" + title + ".jpg");
    }

    /** What stands for the game in the library. */
    String look(String title) {
        return prefs.getString(title + "/" + LOOK, cover(title).isFile() ? OWN_PICTURE : LOGO);
    }

    void setLook(String title, String look) {
        prefs.edit().putString(title + "/" + LOOK, look).apply();
    }

    /** The chosen cover, or null for the game's logo. */
    Bitmap picture(String title) {
        String look = look(title);
        return look.equals(LOGO) ? null : read(look.equals(SCENE) ? new File(folder, "scenes/" + title + ".jpg") : cover(title));
    }

    /** Slow. Keeps a smaller copy of this picture. */
    void setCover(String title, String path, String look) throws IOException {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(path, options);
        options.inSampleSize = Integer.highestOneBit(Math.max(1, options.outWidth / SCENE_WIDTH));
        options.inJustDecodeBounds = false;
        Bitmap picture = BitmapFactory.decodeFile(path, options);
        if (picture == null) {
            throw new IOException("This picture cannot be read.");
        }
        savePicture(cover(title), picture);
        setLook(title, look);
    }

    /** What to look for in a collection of covers: the names of its file and of the game. */
    String[] names(String title) {
        String path = path(title, GAME);
        String file = path != null ? new File(path).getName().replaceFirst("\\.\\w+$", "") : "";
        return new String[] {file, name(title), prefs.getString(title + "/" + NAME, "")};
    }

    private static void savePicture(File file, Bitmap picture) throws IOException {
        file.getParentFile().mkdirs();
        File part = new File(file.getPath() + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            // Both are read by what is in them, whatever the file is called.
            picture.compress(picture.hasAlpha() ? Bitmap.CompressFormat.PNG : Bitmap.CompressFormat.JPEG, 88, out);
        }
        Files.move(part, file);
    }

    // ---- The game's process writes these, so they are files and not preferences ----

    /** Black, as while loading, says nothing about where the game was left. */
    static void saveScene(Context context, String title, Bitmap scene) {
        Bitmap small = Bitmap.createScaledBitmap(scene, 16, 9, true);
        long light = 0;
        for (int i = 0; i < 16 * 9; i++) {
            light += Color.red(small.getPixel(i % 16, i / 16)) + Color.green(small.getPixel(i % 16, i / 16)) + Color.blue(small.getPixel(i % 16, i / 16));
        }
        if (light < 16 * 9 * 3 * 12) {
            return;
        }
        try {
            savePicture(new File(context.getFilesDir(), "scenes/" + title + ".jpg"), scene);
        } catch (IOException e) {
            Log.w("Hingeless", e);
        }
    }

    /** When play stops for a while: how long it went on, and the scene it was left at. */
    static void leave(Context context, Handler handler, SurfaceView surface, String title, long played) {
        played(context, title, played);
        if (surface.getHolder().getSurface().isValid()) {
            Bitmap scene = Bitmap.createBitmap(SCENE_WIDTH, SCENE_WIDTH * surface.getHeight() / Math.max(1, surface.getWidth()), Bitmap.Config.ARGB_8888);
            PixelCopy.request(surface, scene, result -> {
                if (result == PixelCopy.SUCCESS) {
                    saveScene(context, title, scene);
                }
            }, handler);
        }
    }

    private static long time(File file) {
        try {
            return Long.parseLong(new String(java.nio.file.Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8).trim());
        } catch (IOException | NumberFormatException e) {
            return 0;
        }
    }

    /** Add this many milliseconds. When it was written is when the game was last played. */
    static void played(Context context, String title, long more) {
        File file = new File(context.getFilesDir(), "played/" + title);
        try {
            Files.write(file, String.valueOf(time(file) + more));
        } catch (IOException e) {
            Log.w("Hingeless", e);
        }
    }

    /** Such as "Played yesterday  ·  2 h 10 min". */
    String history(String title) {
        File file = new File(folder, "played/" + title);
        long minutes = time(file) / 60000;
        if (!file.isFile()) {
            return "Not played yet";
        }
        long now = System.currentTimeMillis();
        String when = now - file.lastModified() < DateUtils.MINUTE_IN_MILLIS ? "just now"
                : String.valueOf(DateUtils.getRelativeTimeSpanString(file.lastModified(), now, DateUtils.MINUTE_IN_MILLIS));
        return "Played " + when.substring(0, 1).toLowerCase(Locale.ROOT) + when.substring(1)
                + (minutes == 0 ? "" : "  ·  " + (minutes < 60 ? "" : minutes / 60 + " h ") + minutes % 60 + " min");
    }

    /** Whether the game was added by a version that asked less of its file. */
    boolean incomplete(String title) {
        return file(title, GAME) != null && path(title, ART) == null;
    }

    // ---- Slow, these read game files ----

    /** Add the game in this file, or give it this file from now on. The answer is its title ID. */
    String add(String path) throws IOException {
        return add(path, (JSONObject) Native.ask("inspect", "path", path));
    }

    private String add(String path, JSONObject game) throws IOException {
        String title = game.optString("title");
        String icon = game.optString("icon");
        savePixels(new File(icons, title + ".png"), icon, (int) Math.sqrt(icon.length() / 8.0));
        JSONObject logo = game.optJSONObject("logo");
        if (logo != null) {
            savePixels(new File(folder, "logos/" + title + ".png"), logo.optString("pixels"), logo.optInt("width"));
        }
        prefs.edit().putString(title + "/" + GAME, path).putString(title + "/" + NAME, game.optString("name"))
                .putString(title + "/" + EXTRA, game.optString("extra")).putString(title + "/" + ART, "1").commit();
        return title;
    }

    /** Other games with a kit are often in the same folder. Add those that have no file yet. */
    List<String> addNeighbours(File file) {
        List<String> added = new ArrayList<>();
        File[] files = file.getParentFile().listFiles(f -> f.isFile() && !f.equals(file) && fits(f));
        Arrays.sort(files != null ? files : new File[0]);
        for (int i = 0; files != null && i < Math.min(files.length, LOOK_AT); i++) {
            try {
                JSONObject game = (JSONObject) Native.ask("inspect", "path", files[i].getPath());
                String title = game.optString("title");
                // Updates and DLC are the same kind of file, with title IDs of their own.
                if (supported(title) && wants(title, GAME)) {
                    added.add(add(files[i].getPath(), game));
                }
            } catch (IOException ignored) {
                // Encrypted, damaged or something else. Nobody asked for this one.
            }
        }
        return added;
    }

    /** Whether a found file is welcome here: there is none yet, or it is gone, and the player did not say no. */
    private boolean wants(String title, String key) {
        return file(title, key) == null && !refused(title, key);
    }

    private static boolean fits(File file) {
        return Arrays.asList(FILES).contains(file.getName().substring(file.getName().lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
    }

    // ---- The player's folders ----

    List<String> folders(String kind) {
        String folders = prefs.getString(kind, "");
        return folders.isEmpty() ? new ArrayList<>() : new ArrayList<>(Arrays.asList(folders.split("\n")));
    }

    void setFolders(String kind, List<String> folders) {
        prefs.edit().putString(kind, String.join("\n", folders)).apply();
    }

    /** One file a scan found. */
    static final class Found {
        final String path;
        private final JSONObject about;

        Found(String path, JSONObject about) {
            this.path = path;
            this.about = about;
        }

        /** The game it is or belongs to, or an empty text. */
        String title() {
            return about.optString("title");
        }

        String name() {
            return about.optString("name").isEmpty() ? new File(path).getName() : about.optString("name");
        }

        /** GAME, UPDATE, DLC, or an empty text for a file that cannot be read. */
        String kind() {
            return about.optString("kind");
        }

        boolean layout() {
            return supported(title());
        }

        /** Whether the game's layout still goes with this update. */
        boolean fits() {
            return about.optBoolean("fits");
        }

        int version() {
            return about.optInt("version");
        }

        String error() {
            return about.optString("error");
        }
    }

    private File found() {
        return new File(folder, "found.json");
    }

    /** What the last scan saw. */
    List<Found> lastScan() {
        List<Found> files = new ArrayList<>();
        JSONObject seen = seen();
        Set<String> paths = new TreeSet<>();
        seen.keys().forEachRemaining(paths::add);
        for (String path : paths) {
            files.add(new Found(path, seen.optJSONObject(path)));
        }
        return files;
    }

    private JSONObject seen() {
        try {
            return new JSONObject(new String(java.nio.file.Files.readAllBytes(found().toPath()), StandardCharsets.UTF_8));
        } catch (IOException | JSONException e) {
            return new JSONObject();
        }
    }

    /**
     * Look through the player's folders and put what belongs to the games into place. A file that did not
     * change since the last time is not read again. Returns the names of the games this added.
     */
    synchronized List<String> scan(File data, Consumer<String> status) throws IOException {
        Map<String, File> files = new TreeMap<>();
        for (String kind : new String[] {GAME_FOLDERS, ADDON_FOLDERS}) {
            for (String place : folders(kind)) {
                walk(new File(place), DEPTH, files);
            }
        }
        JSONObject before = seen();
        JSONObject now = new JSONObject();
        int at = 0;
        try {
            for (Map.Entry<String, File> entry : files.entrySet()) {
                File file = entry.getValue();
                String stamp = file.length() + "@" + file.lastModified() + "@" + SCAN;
                JSONObject about = before.optJSONObject(entry.getKey());
                status.accept(String.format("Looking at file %,d of %,d", ++at, files.size()));
                if (about == null || !stamp.equals(about.optString("stamp"))) {
                    try {
                        about = (JSONObject) Native.ask("identify", "path", file.getPath(), "data", data.getPath());
                    } catch (IOException e) {
                        about = new JSONObject().put("error", e.getMessage());
                    }
                    about.put("stamp", stamp);
                }
                now.put(entry.getKey(), about);
            }
        } catch (JSONException e) {
            throw new IOException(e);
        }
        Files.write(found(), now.toString());
        return place(lastScan());
    }

    /** Which updates go with a game depends on its kit, so look at the files anew. */
    void forgetScan() throws IOException {
        Files.delete(found());
    }

    private static void walk(File place, int depth, Map<String, File> files) {
        File[] inside = place.listFiles(file -> !file.isHidden());
        for (File file : inside != null ? inside : new File[0]) {
            if (file.isDirectory() && depth > 0) {
                walk(file, depth - 1, files);
            } else if (file.isFile() && fits(file)) {
                files.put(file.getPath(), file);
            }
        }
    }

    private List<String> place(List<Found> files) {
        List<String> added = new ArrayList<>();
        for (Found file : files) {
            if (file.kind().equals(GAME) && file.layout() && wants(file.title(), GAME)) {
                try {
                    added.add(name(add(file.path)));
                } catch (IOException e) {
                    Log.w("Hingeless", e);
                }
            }
        }
        // Of several updates the newest one.
        files.sort(Comparator.comparingInt(file -> -file.version()));
        for (Found file : files) {
            String kind = file.kind();
            if ((kind.equals(UPDATE) || kind.equals(DLC)) && file.fits() && path(file.title(), GAME) != null && wants(file.title(), kind)) {
                prefs.edit().putString(file.title() + "/" + kind, file.path).commit();
            }
        }
        return added;
    }

    private static void savePixels(File file, String pixels, int width) throws IOException {
        if (width == 0 || pixels.isEmpty()) {
            return;
        }
        int[] colors = new int[pixels.length() / 8];
        for (int i = 0; i < colors.length; i++) {
            colors[i] = Integer.parseUnsignedInt(pixels.substring(i * 8, i * 8 + 8), 16);
        }
        file.getParentFile().mkdirs();
        try (FileOutputStream out = new FileOutputStream(file)) {
            Bitmap.createBitmap(colors, width, colors.length / width, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, out);
        }
    }

    // ---- Quick saves ----

    static File quickSave(File data, String title) {
        return new File(data, "quick-" + title + ".state");
    }

    /** Before version 0.3.0 all games shared one. */
    void nameQuickSave(File data) throws IOException {
        File shared = new File(data, "quick.state");
        String title = prefs.getString(OLD, null);
        if (title != null && shared.isFile() && !quickSave(data, title).exists()) {
            Files.move(shared, quickSave(data, title));
        }
    }
}

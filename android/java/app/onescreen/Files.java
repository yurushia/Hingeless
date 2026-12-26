package app.onescreen;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.StandardCopyOption;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Date;
import java.util.Enumeration;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

/** GPU driver packages and save transfers. Nothing here touches the screen. */
final class Files {
    private Files() {}

    /** Driver packages and saves are far smaller. Refuse a runaway archive. */
    private static final long LIMIT = 512L << 20;
    private static final String[] SAVES = {"savedata", "extdata"};
    /** The previous saves during a swap. */
    private static final String RESTORE = ".restore-old";
    /** How many backups are kept. */
    static final int BACKUPS = 50;

    /** Replace a small text file. A crash leaves the old one or the new one, never a part. */
    static void write(File file, String text) throws IOException {
        File folder = file.getParentFile();
        if (!folder.isDirectory() && !folder.mkdirs()) {
            throw new IOException("Cannot create " + folder);
        }
        File staged = new File(folder, "." + file.getName() + ".new");
        try (FileOutputStream out = new FileOutputStream(staged)) {
            out.write(text.getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        move(staged, file);
    }

    static void delete(File file) throws IOException {
        File[] children = file.listFiles();
        if (children != null && !java.nio.file.Files.isSymbolicLink(file.toPath())) {
            for (File child : children) {
                delete(child);
            }
        }
        java.nio.file.Files.deleteIfExists(file.toPath());
    }

    static void move(File from, File to) throws IOException {
        java.nio.file.Files.move(from.toPath(), to.toPath(), StandardCopyOption.ATOMIC_MOVE);
    }

    private static long copy(InputStream in, OutputStream out, long budget) throws IOException {
        byte[] buffer = new byte[1 << 16];
        for (int n; (n = in.read(buffer)) > 0; ) {
            budget -= n;
            if (budget < 0) {
                throw new IOException("The archive is too large.");
            }
            out.write(buffer, 0, n);
        }
        return budget;
    }

    // ---- GPU drivers, in the AdrenoTools package format other emulators use ----

    /** The driver library inside an installed package, or null if it is unusable. */
    static File library(File driver) {
        try {
            String text = new String(
                    java.nio.file.Files.readAllBytes(new File(driver, "meta.json").toPath()),
                    StandardCharsets.UTF_8);
            String name = new JSONObject(text).optString("libraryName");
            File library = new File(driver, new File(name).getName());
            if (!name.isEmpty() && library.isFile()) {
                return library;
            }
        } catch (IOException | JSONException ignored) {
            // Plain archives have no description. Look for the library itself.
        }
        File[] found = driver.listFiles(
                (dir, name) -> name.endsWith(".so") && name.contains("vulkan"));
        return found != null && found.length == 1 ? found[0] : null;
    }

    /** Unpack a driver ZIP and return its folder name. */
    static String installDriver(File archive, File drivers) throws IOException {
        String name = archive.getName().replaceAll("(?i)\\.zip$", "")
                .replaceAll("[^A-Za-z0-9._+ -]", "_");
        if (name.isEmpty() || name.startsWith(".")) {
            name = "driver" + name;
        }
        File staging = new File(drivers, ".installing");
        delete(staging);
        if (!staging.mkdirs()) {
            throw new IOException("Cannot create the driver folder.");
        }
        try (ZipFile zip = new ZipFile(archive)) {
            long budget = LIMIT;
            for (Enumeration<? extends ZipEntry> e = zip.entries(); e.hasMoreElements(); ) {
                ZipEntry entry = e.nextElement();
                // Packages are flat. Taking only the last part also defeats "../".
                String file = new File(entry.getName()).getName();
                if (entry.isDirectory() || !(file.endsWith(".so") || file.equals("meta.json"))) {
                    continue;
                }
                try (InputStream in = zip.getInputStream(entry);
                        OutputStream out = new FileOutputStream(new File(staging, file))) {
                    budget = copy(in, out, budget);
                }
            }
            if (library(staging) == null) {
                throw new IOException("This ZIP has no Vulkan driver in it.");
            }
            File target = new File(drivers, name);
            delete(target);
            move(staging, target);
        } finally {
            delete(staging);
        }
        return name;
    }

    // ---- Data folders, which can live on another storage device ----

    /** Create a folder and make sure Android lets this app write to it. */
    static void prepare(File folder) throws IOException {
        if (!folder.isDirectory() && !folder.mkdirs()) {
            throw new IOException("Cannot create " + folder);
        }
        File probe = new File(folder, ".write-test");
        delete(probe);
        if (!probe.createNewFile()) {
            throw new IOException("Cannot write to " + folder);
        }
        delete(probe);
    }

    static long size(File file) {
        File[] children = file.listFiles();
        if (children == null) {
            return file.length();
        }
        long size = 0;
        for (File child : children) {
            size += size(child);
        }
        return size;
    }

    interface Progress {
        void at(int done, int total);
    }

    /** Copy a folder beside its destination, then publish it whole. The source stays. */
    static void copyFolder(File from, File to, Progress progress) throws IOException {
        File staging = new File(to.getParentFile(), to.getName() + ".moving");
        delete(staging);
        try {
            prepare(staging);
            // Leave room for the file system and the next save.
            long needed = size(from) + (64L << 20);
            if (staging.getUsableSpace() < needed) {
                throw new IOException("Not enough space. This needs " + (needed >> 20) + " MB.");
            }
            int total = count(from);
            int[] done = {0};
            copy(from, staging, () -> progress.at(++done[0], total));
            // Callers check for data first. Only the game's lock file may be left.
            delete(new File(to, ".session"));
            if (to.isDirectory() && !to.delete()) {
                throw new IOException(to + " is not empty.");
            }
            move(staging, to);
        } finally {
            delete(staging);
        }
    }

    private static int count(File file) {
        File[] children = file.listFiles();
        if (children == null) {
            return 1;
        }
        int count = 0;
        for (File child : children) {
            count += count(child);
        }
        return count;
    }

    /** Copy a file or a folder. Every file is on the storage device when this returns. */
    private static void copy(File from, File to, Runnable copied) throws IOException {
        if (from.isDirectory()) {
            File[] children = from.listFiles();
            if (children == null) {
                throw new IOException("Cannot read " + from);
            }
            if (!to.isDirectory() && !to.mkdir()) {
                throw new IOException("Cannot create " + to);
            }
            for (File child : children) {
                copy(child, new File(to, child.getName()), copied);
            }
            return;
        }
        try (InputStream in = new FileInputStream(from);
                FileOutputStream out = new FileOutputStream(to)) {
            copy(in, out, Long.MAX_VALUE);
            out.getFD().sync();
        }
        if (to.length() != from.length()) {
            throw new IOException("Cannot copy " + from.getName());
        }
        copied.run();
    }

    // ---- Saves. Game saves and ExtData always travel together. ----

    /** The game something in savedata or extdata belongs to. Each has a folder and a file ending in ".format". */
    private static String owner(String name) {
        return name.endsWith(".format") ? name.substring(0, name.length() - ".format".length()) : name;
    }

    private static boolean holds(File folder, Set<String> games) {
        String[] names = folder.list();
        for (String name : names != null ? names : new String[0]) {
            if (games == null || games.contains(owner(name))) {
                return true;
            }
        }
        return false;
    }

    /** Only the saves of these games, by the names of their folders. Null stands for all games. */
    /** Paths, one to a line, after the folder from has become to. */
    static String follow(String paths, File from, File to) {
        String[] lines = paths.split("\n", -1);
        for (int i = 0; i < lines.length; i++) {
            if (lines[i].equals(from.getPath()) || lines[i].startsWith(from.getPath() + "/")) {
                lines[i] = to.getPath() + lines[i].substring(from.getPath().length());
            }
        }
        return String.join("\n", lines);
    }

    static void exportSaves(File user, File archive, Set<String> games) throws IOException {
        if (!holds(new File(user, "savedata"), games)) {
            throw new IOException("There are no saves yet.");
        }
        File parent = archive.getParentFile();
        if (parent != null && !parent.isDirectory() && !parent.mkdirs()) {
            throw new IOException("Cannot create " + parent);
        }
        try (ZipOutputStream out = new ZipOutputStream(new FileOutputStream(archive))) {
            for (String name : SAVES) {
                File[] saves = new File(user, name).listFiles(f -> games == null || games.contains(owner(f.getName())));
                if (saves != null) {
                    out.putNextEntry(new ZipEntry("user/" + name + "/"));
                    out.closeEntry();
                    Arrays.sort(saves);
                    for (File save : saves) {
                        add(out, save, "user/" + name + "/" + save.getName());
                    }
                }
            }
        } catch (IOException e) {
            delete(archive);
            throw e;
        }
    }

    private static void add(ZipOutputStream out, File file, String name) throws IOException {
        File[] children = file.listFiles();
        if (children != null) {
            out.putNextEntry(new ZipEntry(name + "/"));
            out.closeEntry();
            Arrays.sort(children);
            for (File child : children) {
                add(out, child, name + "/" + child.getName());
            }
        } else if (file.isFile()) {
            out.putNextEntry(new ZipEntry(name));
            try (InputStream in = new FileInputStream(file)) {
                copy(in, out, Long.MAX_VALUE);
            }
            out.closeEntry();
        }
    }

    /** The folder an entry's savedata or extdata is in, ending in a slash unless empty. Null without one. */
    private static String root(String entry) {
        StringBuilder root = new StringBuilder();
        for (String part : entry.split("/")) {
            if (Arrays.asList(SAVES).contains(part)) {
                return root.toString();
            }
            root.append(part).append('/');
        }
        return null;
    }

    /** A whole profile also holds backups. Only one folder in the ZIP can be the current saves. */
    private static String root(ZipFile zip) throws IOException {
        Set<String> roots = new TreeSet<>();
        for (Enumeration<? extends ZipEntry> e = zip.entries(); e.hasMoreElements(); ) {
            String root = root(path(e.nextElement()));
            if (root != null) {
                roots.add(root);
            }
        }
        if (roots.isEmpty()) {
            throw new IOException("This ZIP has no savedata folder in it.");
        }
        if (roots.size() > 1) {
            roots.removeIf(root -> !root.equals("user/") && !root.endsWith("/user/"));
        }
        if (roots.size() != 1) {
            throw new IOException("This ZIP holds more than one set of saves. Make one of only the user folder.");
        }
        return roots.iterator().next();
    }

    private static String path(ZipEntry entry) throws IOException {
        String path = entry.getName().replace('\\', '/');
        if (Arrays.asList(path.split("/")).contains("..")) {
            throw new IOException("This ZIP has an invalid path in it.");
        }
        return path;
    }

    /**
     * Replace the saves of these games in one step, or of every game in the ZIP for null. Other games keep theirs.
     * Until that is done the old ones are in RESTORE, and recover() puts them back if this was interrupted.
     */
    static void importSaves(File archive, File profile, Set<String> games) throws IOException {
        File user = new File(profile, "user");
        File old = new File(profile, RESTORE);
        recover(profile);
        File staging = new File(profile, ".import");
        delete(staging);
        try (ZipFile zip = new ZipFile(archive)) {
            String root = root(zip);
            long budget = LIMIT;
            for (Enumeration<? extends ZipEntry> e = zip.entries(); e.hasMoreElements(); ) {
                ZipEntry entry = e.nextElement();
                String path = path(entry);
                if (!root.equals(root(path))) {
                    continue;
                }
                // savedata or extdata, then the game
                String[] parts = path.substring(root.length()).split("/");
                if (parts.length > 1 && games != null && !games.contains(owner(parts[1]))) {
                    continue;
                }
                File target = new File(staging, path.substring(root.length()));
                File folder = entry.isDirectory() ? target : target.getParentFile();
                if (!folder.isDirectory() && !folder.mkdirs()) {
                    throw new IOException("Cannot create " + folder);
                }
                if (!entry.isDirectory()) {
                    try (InputStream in = zip.getInputStream(entry);
                            FileOutputStream out = new FileOutputStream(target)) {
                        budget = copy(in, out, budget);
                        out.getFD().sync();
                    }
                }
            }
            if (!holds(new File(staging, "savedata"), null)) {
                throw new IOException(games != null ? "There are no saves of this game in it." : "This ZIP has no saves in it.");
            }
            Set<String> replaced = new TreeSet<>(games != null ? games : new TreeSet<>());
            for (String name : SAVES) {
                String[] found = new File(staging, name).list();
                for (String save : found != null ? found : new String[0]) {
                    replaced.add(owner(save));
                }
            }
            for (String name : SAVES) {
                File[] kept = new File(user, name).listFiles(f -> !replaced.contains(owner(f.getName())));
                for (File save : kept != null ? kept : new File[0]) {
                    File folder = new File(staging, name);
                    if (!folder.isDirectory() && !folder.mkdirs()) {
                        throw new IOException("Cannot create " + folder);
                    }
                    copy(save, new File(folder, save.getName()), () -> { });
                }
            }
            // Keep what the game stores beside its saves.
            File[] others = user.listFiles(f -> !Arrays.asList(SAVES).contains(f.getName()));
            for (File other : others != null ? others : new File[0]) {
                copy(other, new File(staging, other.getName()), () -> { });
            }
            boolean had = user.exists();
            if (had) {
                move(user, old);
            }
            try {
                move(staging, user);
            } catch (IOException e) {
                if (had) {
                    move(old, user);
                }
                throw e;
            }
            // The new ones are in place. Failing now would say otherwise, and recover() keeps what is left.
            try {
                delete(old);
            } catch (IOException ignored) {
                // Only takes space.
            }
        } finally {
            delete(staging);
        }
    }

    /** Finish an import that was cut short, before anything looks for the saves. */
    static void recover(File data) throws IOException {
        File user = new File(data, "user");
        File old = new File(data, RESTORE);
        if (old.exists()) {
            File target = user;
            for (long now = System.currentTimeMillis(); target.exists(); now++) {
                target = new File(data, "recovered-" + now);
            }
            move(old, target);
        }
    }

    /** Bring in a game's saves from another folder like this one, unless it has some here. The old ones stay. */
    static void adopt(File from, File data, String game) throws IOException {
        File old = new File(from, "user/savedata/" + game);
        File now = new File(data, "user/savedata/" + game);
        if (!old.isDirectory() || now.exists()) {
            return;
        }
        // The folder comes last, so that a copy that was cut short is made again.
        String format = game + ".format";
        if (new File(old.getParentFile(), format).isFile()) {
            prepare(now.getParentFile());
            copy(new File(old.getParentFile(), format), new File(now.getParentFile(), format), () -> { });
        }
        copyFolder(old, now, (done, total) -> { });
    }

    // ---- Backups, which are exports kept with the game's data ----

    /** The newest first. */
    static List<File> backups(File data) {
        File[] found = new File(data, "backups").listFiles((folder, name) -> name.matches("\\d{8}-\\d{6}-\\d{3}\\.zip"));
        List<File> backups = new ArrayList<>(Arrays.asList(found != null ? found : new File[0]));
        backups.sort((a, b) -> b.getName().compareTo(a.getName()));
        return backups;
    }

    static boolean hasSaves(File data) {
        return holds(new File(data, "user/savedata"), null);
    }

    /** False when the last backup already holds the same saves. */
    static boolean backUp(File data) throws IOException {
        File user = new File(data, "user");
        File folder = new File(data, "backups");
        File staged = new File(folder, ".new");
        exportSaves(user, staged, null);
        List<File> before = backups(data);
        try {
            if (!before.isEmpty() && contents(before.get(0)).equals(contents(staged))) {
                return false;
            }
            // The names sort by time, so each has to be later than the last.
            SimpleDateFormat stamp = new SimpleDateFormat("yyyyMMdd-HHmmss-SSS", Locale.ROOT);
            long now = System.currentTimeMillis();
            while (new File(folder, stamp.format(new Date(now)) + ".zip").exists()) {
                now++;
            }
            File backup = new File(folder, stamp.format(new Date(now)) + ".zip");
            move(staged, backup);
        } finally {
            delete(staged);
        }
        for (int i = BACKUPS - 1; i < before.size(); i++) {
            delete(before.get(i));
        }
        return true;
    }

    /** What an archive holds. A damaged one is equal to none. */
    private static String contents(File archive) {
        StringBuilder text = new StringBuilder();
        try (ZipFile zip = new ZipFile(archive)) {
            for (Enumeration<? extends ZipEntry> e = zip.entries(); e.hasMoreElements(); ) {
                ZipEntry entry = e.nextElement();
                text.append(entry.getName()).append(' ').append(entry.getSize()).append(' ').append(entry.getCrc()).append('\n');
            }
        } catch (IOException e) {
            text.append(archive).append(" is damaged");
        }
        return text.toString();
    }

    /** Import, with the saves that go backed up first. */
    static void replaceSaves(File archive, File data, Set<String> games) throws IOException {
        recover(data);
        if (hasSaves(data)) {
            backUp(data);
        }
        importSaves(archive, data, games);
    }
}

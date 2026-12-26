package app.onescreen;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Runs on the build machine. Losing somebody's saves is the worst thing this app can do. */
final class FilesTest {
    private interface Step {
        void run() throws IOException;
    }

    public static void main(String[] args) throws IOException {
        File root = java.nio.file.Files.createTempDirectory("hingeless").toFile();
        try {
            imports(new File(root, "import"));
            interrupted(new File(root, "interrupted"));
            moves(new File(root, "move"));
            backups(new File(root, "backups"));
            games(new File(root, "games"));
            adopts(new File(root, "adopt"));
            check("/a/New/data\n/a/OldGames/x\n/a/New".equals(
                    Files.follow("/a/Old/data\n/a/OldGames/x\n/a/Old", new File("/a/Old"), new File("/a/New"))), "paths did not follow their folder");
        } finally {
            Files.delete(root);
        }
        System.out.println("Save transfers: all tests passed");
    }

    private static void adopts(File root) throws IOException {
        File data = new File(root, "data");
        File old = new File(data, "smt4");
        Files.adopt(old, data, "T");
        check(!new File(data, "user").exists(), "a game without old saves got some");
        put(old, "user/savedata/T/slot1", "old");
        put(old, "user/savedata/T.format", "form");
        put(old, "user/savedata/U/slot1", "other");
        Files.adopt(old, data, "T");
        equal(read(new File(data, "user/savedata")), "{T.format=form, T/slot1=old}");
        equal(read(new File(old, "user/savedata")), "{T.format=form, T/slot1=old, U/slot1=other}");
        // Never over what was saved since.
        put(data, "user/savedata/T/slot1", "new");
        Files.adopt(old, data, "T");
        equal(read(new File(data, "user/savedata")), "{T.format=form, T/slot1=new}");
    }

    private static void imports(File root) throws IOException {
        File zip = new File(root, "saves.zip");
        File profile = new File(root, "saves");
        put(profile, "user/savedata/T/slot1", "mine");
        put(profile, "user/extdata/T/x", "mine");
        put(profile, "user/nand/config", "kept");

        // A whole PC profile, in both orders. Slot 2 only exists in a backup.
        String[][] orders = {
            {"p/backups/1-a/savedata/T/slot2", "old", "p/backups/1-a/savedata/T/slot1", "old", "p/user/savedata/T/slot1", "new"},
            {"p/user/savedata/T/slot1", "new", "p/backups/1-a/savedata/T/slot1", "old", "p/backups/1-a/savedata/T/slot2", "old"},
        };
        for (String[] order : orders) {
            zip(zip, order);
            Files.importSaves(zip, profile, null);
            equal(read(new File(profile, "user")), "{nand/config=kept, savedata/T/slot1=new}");
        }
        // The app backs up before it imports, see replaceSaves. No second copy is left to take up space.
        equal(String.join(" ", new TreeSet<>(Arrays.asList(profile.list()))), "user");

        // Every other accepted shape: an export, the folder's contents, and one backup.
        for (String prefix : new String[] {"user/", "", "1-a/", "user\\"}) {
            zip(zip, prefix + "savedata/T/slot1", prefix);
            Files.importSaves(zip, profile, null);
            equal(read(new File(profile, "user/savedata")), "{T/slot1=" + prefix + "}");
        }
        Files.exportSaves(new File(profile, "user"), zip, null);
        Map<String, String> before = read(new File(profile, "user"));
        Files.importSaves(zip, profile, null);
        equal(read(new File(profile, "user")), before.toString());

        // Anything unclear changes nothing.
        String[][] refused = {
            {"backups/1-a/savedata/s", "1", "backups/2-b/savedata/s", "2"},
            {"readme.txt", "none"},
            {"user/extdata/T/x", "only"},
            {"user/savedata/../../../escape", "bad"},
        };
        for (String[] entries : refused) {
            zip(zip, entries);
            fails(() -> Files.importSaves(zip, profile, null));
            equal(read(new File(profile, "user")), before.toString());
        }
        equal(String.valueOf(new File(root, "escape").exists()), "false");
        check(!new File(profile, ".import").exists(), "the staging folder is left behind");
    }

    private static void interrupted(File profile) throws IOException {
        // Killed between the two renames of an earlier import.
        put(profile, ".restore-old/savedata/T/slot1", "mine");
        File zip = new File(profile, "saves.zip");
        zip(zip, "user/savedata/T/slot1", "new");
        Files.recover(profile);
        equal(read(new File(profile, "user")), "{savedata/T/slot1=mine}");
        // One that is not interrupted leaves nothing behind.
        Files.importSaves(zip, profile, null);
        equal(read(profile).keySet(), "[saves.zip, user/savedata/T/slot1]");
        // Killed after the second rename. Both sets of saves stay.
        put(profile, ".restore-old/savedata/T/slot1", "older");
        Files.recover(profile);
        equal(read(new File(profile, "user")), "{savedata/T/slot1=new}");
        check(read(profile).containsValue("older"), "the saves from before are gone");
    }

    private static void moves(File root) throws IOException {
        File from = new File(root, "app/saves");
        File to = new File(root, "card/saves");
        put(from, "user/savedata/T/slot1", "mine");
        put(from, "backups/1-a/savedata/T/slot1", "old");
        put(to, ".session", "");
        int[] last = {0, 0};
        Files.copyFolder(from, to, (done, total) -> {
            last[0] = done;
            last[1] = total;
        });
        equal(last[0] + "/" + last[1], "2/2");
        equal(read(to), read(from).toString());
        // Another profile in the way is never replaced.
        put(from, "user/savedata/T/slot1", "changed");
        fails(() -> Files.copyFolder(from, to, (done, total) -> { }));
        equal(read(new File(to, "user")), "{savedata/T/slot1=mine}");
        check(!new File(root, "card/saves.moving").exists(), "the staging folder is left behind");
    }

    private static void backups(File data) throws IOException {
        fails(() -> Files.backUp(data));
        put(data, "user/savedata/T/slot1", "first");
        check(Files.backUp(data), "the first backup");
        check(!Files.backUp(data), "the same saves twice");
        put(data, "user/savedata/T/slot1", "second");
        check(Files.backUp(data), "changed saves");
        equal(Files.backups(data).size(), "2");
        // Going back keeps what was there.
        put(data, "user/savedata/T/slot1", "third");
        Files.replaceSaves(Files.backups(data).get(1), data, null);
        equal(read(new File(data, "user")), "{savedata/T/slot1=first}");
        equal(Files.backups(data).size(), "3");
        for (int i = 0; i < Files.BACKUPS + 5; i++) {
            put(data, "user/savedata/T/slot1", "more " + i);
            Files.backUp(data);
        }
        equal(Files.backups(data).size(), String.valueOf(Files.BACKUPS));
    }

    /** Several games side by side. What happens to one never touches another. */
    private static void games(File data) throws IOException {
        File zip = new File(data, "one.zip");
        put(data, "user/savedata/A/slot", "a1");
        put(data, "user/savedata/A.format", "a1");
        put(data, "user/savedata/B/slot", "b1");
        put(data, "user/savedata/B.format", "b1");
        put(data, "user/extdata/9/x", "b1");
        Set<String> a = new TreeSet<>(Arrays.asList("A"));
        Set<String> b = new TreeSet<>(Arrays.asList("B", "9"));

        // An export of one game holds only that one, and brings back only that one.
        Files.exportSaves(new File(data, "user"), zip, a);
        put(data, "user/savedata/A/slot", "a2");
        put(data, "user/savedata/B/slot", "b2");
        Files.importSaves(zip, data, null);
        equal(read(new File(data, "user")), "{extdata/9/x=b1, savedata/A.format=a1, savedata/A/slot=a1, savedata/B.format=b1, savedata/B/slot=b2}");

        // A backup holds all games. Going back with one leaves the other, also its newer extra data.
        Files.backUp(data);
        put(data, "user/savedata/A/slot", "a3");
        put(data, "user/savedata/B/slot", "b3");
        put(data, "user/extdata/9/x", "b3");
        Files.replaceSaves(Files.backups(data).get(0), data, a);
        equal(read(new File(data, "user")), "{extdata/9/x=b3, savedata/A.format=a1, savedata/A/slot=a1, savedata/B.format=b1, savedata/B/slot=b3}");
        Files.replaceSaves(Files.backups(data).get(1), data, b);
        equal(read(new File(data, "user")), "{extdata/9/x=b1, savedata/A.format=a1, savedata/A/slot=a1, savedata/B.format=b1, savedata/B/slot=b2}");

        // A game that is not in the ZIP changes nothing.
        Map<String, String> before = read(new File(data, "user"));
        fails(() -> Files.importSaves(zip, data, b));
        fails(() -> Files.exportSaves(new File(data, "user"), zip, new TreeSet<>(Arrays.asList("C"))));
        equal(read(new File(data, "user")), before.toString());
    }

    private static void put(File root, String path, String text) throws IOException {
        File file = new File(root, path);
        file.getParentFile().mkdirs();
        java.nio.file.Files.write(file.toPath(), text.getBytes(StandardCharsets.UTF_8));
    }

    private static void zip(File file, String... entries) throws IOException {
        file.getParentFile().mkdirs();
        try (OutputStream out = new FileOutputStream(file); ZipOutputStream zip = new ZipOutputStream(out)) {
            for (int i = 0; i < entries.length; i += 2) {
                zip.putNextEntry(new ZipEntry(entries[i]));
                zip.write(entries[i + 1].getBytes(StandardCharsets.UTF_8));
                zip.closeEntry();
            }
        }
    }

    /** Every file below a folder, by its path. */
    private static Map<String, String> read(File folder) throws IOException {
        Map<String, String> found = new TreeMap<>();
        File[] children = folder.listFiles();
        for (File child : children != null ? children : new File[0]) {
            if (child.isDirectory()) {
                read(child).forEach((path, text) -> found.put(child.getName() + "/" + path, text));
            } else {
                found.put(child.getName(), new String(java.nio.file.Files.readAllBytes(child.toPath()), StandardCharsets.UTF_8));
            }
        }
        return found;
    }

    private static void fails(Step step) {
        try {
            step.run();
        } catch (IOException expected) {
            return;
        }
        throw new AssertionError("expected a refusal");
    }

    private static void equal(Object actual, String expected) {
        check(actual.toString().equals(expected), "expected " + expected + " but got " + actual);
    }

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new AssertionError(message);
        }
    }
}

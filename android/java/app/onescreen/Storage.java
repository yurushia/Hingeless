package app.onescreen;

import android.app.AlertDialog;
import android.content.SharedPreferences;
import android.media.MediaScannerConnection;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.text.format.Formatter;
import android.view.ViewGroup;
import android.widget.TextView;

import java.io.File;
import java.io.IOException;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/** Where saves, mods and settings live, and what can be done with them. */
final class Storage {
    /** The folder, when it is not in the app's own storage. */
    private static final String DATA = "data";

    private final MainActivity app;

    Storage(MainActivity app) {
        this.app = app;
    }

    /** Up to version 0.6.0 the app was called OneScreen, and so was its folder. */
    File shared() {
        File storage = Environment.getExternalStorageDirectory();
        File before = new File(storage, "OneScreen");
        File now = new File(storage, "Hingeless");
        if (!before.isDirectory() || now.exists()) {
            return now;
        }
        // An open game has files in there. The next start gets to it.
        if (app.gameRuns() || !before.renameTo(now)) {
            return before;
        }
        SharedPreferences.Editor edit = app.prefs.edit();
        for (Map.Entry<String, ?> entry : app.prefs.getAll().entrySet()) {
            if (entry.getValue() instanceof String) {
                edit.putString(entry.getKey(), Files.follow((String) entry.getValue(), before, now));
            }
        }
        if (!edit.commit() && now.renameTo(before)) {
            return before;
        }
        return now;
    }

    File data() {
        String path = app.prefs.getString(DATA, null);
        return path != null ? new File(path) : new File(app.getFilesDir(), "data");
    }

    /** A removed SD card, or a folder deleted by hand. Never replace it with an empty one. */
    boolean missing() {
        return app.prefs.getString(DATA, null) != null && Environment.isExternalStorageManager() && !data().isDirectory();
    }

    /** False, after a message, while the card with the game's data is out. */
    boolean reachable() {
        if (missing()) {
            app.message("Game data is missing", Browser.location(app, data()) + " cannot be reached. Insert the SD card it is on, or choose "
                    + "another location in the settings.");
            return false;
        }
        return moved();
    }

    /** Up to version 0.7.0 SMT IV had an engine of its own, with its saves in another folder. */
    private boolean moved() {
        try {
            Files.recover(data());
            Files.adopt(new File(data(), "smt4"), data(), "00040000000E5C00");
            return true;
        } catch (IOException e) {
            app.message("Shin Megami Tensei IV", "Its saves from the last version could not be copied to where they are now.\n\n" + e.getMessage());
            return false;
        }
    }

    /** A paused game still has its files open, and would write its old saves over new ones. */
    private boolean closed(String what) {
        if (app.gameRuns()) {
            app.message(what, "A game is still open. Save and quit it first.");
            return false;
        }
        return true;
    }

    private String place() {
        return app.prefs.getString(DATA, null) == null ? "App storage" : Browser.location(app, data());
    }

    void describePlace(TextView detail) {
        detail.setText((missing() ? "Missing: " : "") + place());
        detail.setTextColor(app.getColor(missing() ? R.color.warning : R.color.muted));
    }

    private List<File> removable() {
        List<File> found = new ArrayList<>();
        for (StorageVolume volume : app.getSystemService(StorageManager.class).getStorageVolumes()) {
            if (volume.isRemovable() && volume.getDirectory() != null
                    && Environment.MEDIA_MOUNTED.equals(volume.getState())) {
                found.add(volume.getDirectory());
            }
        }
        return found;
    }

    private static boolean hasData(File folder) {
        String[] names = folder.list();
        return names != null && names.length != 0;
    }

    void chooseLocation() {
        List<String> labels = new ArrayList<>();
        List<File> parents = new ArrayList<>();
        labels.add("App storage");
        parents.add(null);
        for (File volume : removable()) {
            labels.add(Browser.name(app, volume));
            parents.add(volume);
        }
        labels.add("Choose a folder…");
        String current = app.prefs.getString(DATA, null);
        int checked = current == null ? 0 : labels.size() - 1;
        for (int i = 1; i < parents.size(); i++) {
            if (inside(parents.get(i)).getPath().equals(current)) {
                checked = i;
            }
        }
        int selected = checked;
        Rows.show(new AlertDialog.Builder(app).setTitle("Game data location")
                .setSingleChoiceItems(labels.toArray(new String[0]), checked, (dialog, which) -> {
                    dialog.dismiss();
                    if (which == labels.size() - 1) {
                        app.choose("Game data location", path -> relocate(inside(new File(path))));
                    } else if (which != selected) {
                        File parent = parents.get(which);
                        relocate(parent != null ? inside(parent) : null);
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Keep to one recognizable folder, also when that folder itself is chosen. */
    private File inside(File parent) {
        File before = new File(parent, "OneScreen");
        boolean own = parent.getName().equals("Hingeless") || parent.getName().equals("OneScreen");
        return new File(own ? parent : before.isDirectory() ? before : new File(parent, "Hingeless"), "data");
    }

    /** Null stands for the app's own storage. */
    private void relocate(File target) {
        if (!app.storageAllowed() || !closed("Game data location")) {
            return;
        }
        File from = data();
        File to = target != null ? target : new File(app.getFilesDir(), "data");
        if (from.equals(to)) {
            return;
        }
        if (to.toPath().startsWith(from.toPath())) {
            app.message("Game data location", "Choose a folder outside the current one.");
            return;
        }
        String place = target != null ? Browser.location(app, target) : "app storage";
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
            question = "Move saves, mods and settings (" + Formatter.formatShortFileSize(app, Files.size(from)) + ") to " + place + "?";
        }
        if (target == null) {
            question += "\n\nUninstalling Hingeless deletes app storage.";
        }
        Rows.show(new AlertDialog.Builder(app).setTitle("Game data location").setMessage(question)
                .setPositiveButton(leave ? "Use this location" : "Move", (dialog, which) -> app.work("Game data location", progress -> {
                    if (leave) {
                        Files.prepare(to);
                    } else {
                        Files.copyFolder(from, to, progress);
                    }
                    if (!app.prefs.edit().putString(DATA, target != null ? target.getPath() : null).commit()) {
                        throw new IOException("Cannot save this choice. Nothing was changed.");
                    }
                    if (!leave) {
                        Files.delete(from);
                    }
                    return "Hingeless now keeps saves, mods and settings in " + place + ".";
                }))
                .setNegativeButton(android.R.string.cancel, null));
    }

    void savesPage(Section page) {
        ViewGroup group = Rows.group(page.groups, app.library.name(app.library.chosen()));
        Page.row(group, "Save backups", "Made at each start. Go back to an earlier one", this::backups);
        Page.row(group, "Export saves", "As a ZIP, to Downloads or a folder you choose", this::exportSaves);
        Page.row(group, "Import saves", "From Hingeless, 3comp or Citra ZIP", this::importSaves);
        page.row(group, "Save folder", () -> Rows.show(new AlertDialog.Builder(app).setTitle("Save folder")
                .setMessage(saveFolder() + "\n\nAll games keep their data in the same place.")
                .setPositiveButton(android.R.string.ok, null)
                .setNeutralButton("Change the place", (dialog, which) -> chooseLocation())), detail -> detail.setText(saveFolder().getPath()));
    }

    private File saveFolder() {
        return new File(data(), "user/savedata/" + app.library.chosen());
    }

    private void backups() {
        if (app.storageAllowed() && reachable()) {
            new BackupsMenu(app, data(), app.library.name(app.library.chosen()), app.library.saves(app.library.chosen()), () -> closed("Save backups")).show();
        }
    }

    private void exportSaves() {
        if (reachable() && app.storageAllowed()) {
            File downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
            Rows.show(new AlertDialog.Builder(app).setTitle("Export saves")
                    .setMessage("Your saves from " + app.library.name(app.library.chosen()) + " go to Downloads as a ZIP.")
                    .setPositiveButton("Export", (dialog, which) -> exportSaves(downloads))
                    .setNeutralButton("Choose a folder…", (dialog, which) -> app.choose("Export saves", path -> exportSaves(new File(path))))
                    .setNegativeButton(android.R.string.cancel, null));
        }
    }

    private void exportSaves(File folder) {
        if (reachable()) {
            String stamp = new SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(new Date());
            String title = app.library.chosen();
            File archive = new File(folder, app.library.shortName(title).replaceAll("[^A-Za-z0-9]+", "-") + "-saves-" + stamp + ".zip");
            app.work("Export saves", progress -> {
                Files.recover(data());
                Files.exportSaves(new File(data(), "user"), archive, app.library.saves(title));
                // So that it is listed over USB and in the Files app at once.
                MediaScannerConnection.scanFile(app, new String[] {archive.getPath()}, null, null);
                return "Saved as " + archive.getName() + " in " + Browser.location(app, folder) + ".";
            });
        }
    }

    private void importSaves() {
        if (!reachable() || !closed("Import saves")) {
            return;
        }
        app.choose("Saves ZIP", path -> Rows.show(new AlertDialog.Builder(app).setTitle("Replace your saves?")
                .setMessage("Each game in\n" + path + "\ngets its saves from there. Games that are not in it keep theirs.\n\nThe current saves are kept under Save backups.")
                .setPositiveButton("Replace", (dialog, button) -> app.work("Import saves", progress -> {
                    Files.replaceSaves(new File(path), data(), null);
                    return "Imported. Start the game to load them.";
                }))
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE), "zip");
    }
}

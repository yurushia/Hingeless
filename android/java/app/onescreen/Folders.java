package app.onescreen;

import android.app.AlertDialog;
import android.os.Environment;
import android.util.Log;
import android.view.ViewGroup;
import android.widget.TextView;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Predicate;

/** The folders with games, and the files found in them. */
final class Folders {
    private static final String GAME = Library.GAME;
    private static final String UPDATE = Library.UPDATE;
    private static final String DLC = Library.DLC;

    private final MainActivity app;

    Folders(MainActivity app) {
        this.app = app;
    }

    void describeFolders(TextView detail, String kind) {
        List<String> folders = app.library.folders(kind);
        boolean gone = Environment.isExternalStorageManager() && folders.stream().anyMatch(folder -> !new File(folder).isDirectory());
        detail.setText((gone ? "Missing: " : "") + (folders.isEmpty() ? "None yet" : folders.size() == 1 ? folders.get(0) : folders.size() + " folders"));
        detail.setTextColor(app.getColor(gone ? R.color.warning : R.color.muted));
    }

    void folders(String kind) {
        if (app.library.folders(kind).isEmpty()) {
            addFolder(kind, () -> { });
            return;
        }
        boolean games = kind.equals(Library.GAME_FOLDERS);
        new Section(app, games ? "Game folders" : "Update and DLC folders", "Folders inside them count too", page -> {
            ViewGroup group = Rows.group(page.groups, "Folders");
            for (String folder : app.library.folders(kind)) {
                Page.row(group, folder, new File(folder).isDirectory() ? "Choose to stop using it" : "Missing. Is its SD card in?",
                        () -> Rows.show(new AlertDialog.Builder(app).setTitle("Stop using this folder?")
                                .setMessage(folder + "\n\nThe files in it stay, and so do games already in the app.library.")
                                .setPositiveButton("Stop using it", (dialog, which) -> {
                                    List<String> left = app.library.folders(kind);
                                    left.remove(folder);
                                    app.library.setFolders(kind, left);
                                    page.refill();
                                    app.refresh();
                                })
                                .setNegativeButton(android.R.string.cancel, null)));
            }
            Page.row(group, "Add another folder", games ? "Games, on any storage" : "Matched to their games by themselves",
                    () -> addFolder(kind, page::refill));
        }).show();
    }

    void addFolder(String kind, Runnable after) {
        app.choose(kind.equals(Library.GAME_FOLDERS) ? "Folder with games" : "Folder with updates and DLC", path -> {
            List<String> folders = app.library.folders(kind);
            if (!folders.contains(path)) {
                folders.add(path);
                app.library.setFolders(kind, folders);
            }
            after.run();
            scan();
        });
    }

    /** Look through the folders, then show what is in them. */
    void scan() {
        if (app.library.folders(Library.GAME_FOLDERS).isEmpty() && app.library.folders(Library.ADDON_FOLDERS).isEmpty()) {
            folders(Library.GAME_FOLDERS);
        } else if (app.storageAllowed()) {
            Work.run(app, "Scanning your folders", status -> {
                app.library.scan(app.storage.data(), status);
                return null;
            }, () -> {
                app.refresh();
                foundPage();
            });
        }
    }

    String counted() {
        int supported = 0;
        List<Library.Found> files = app.library.lastScan();
        for (Library.Found file : files) {
            supported += file.kind().equals(GAME) && file.layout() ? 1 : 0;
        }
        return files.isEmpty() ? "Nothing yet" : supported + " supported, " + (files.size() - supported) + " other";
    }

    void foundPage() {
        List<Library.Found> files = app.library.lastScan();
        if (files.isEmpty()) {
            app.message("Files found", "There are no .3ds, .cci, .cxi, .cia or .zcci files in your folders.");
            return;
        }
        new Section(app, "Files found", counted(), page -> {
            found(page, "Supported", file -> file.kind().equals(GAME) && file.layout());
            found(page, "Updates and DLC", file -> file.kind().equals(UPDATE) || file.kind().equals(DLC));
            found(page, "Not supported yet", file -> file.kind().equals(GAME) && !file.layout());
            found(page, "Cannot be read", file -> file.kind().isEmpty());
        }).show();
    }

    private void found(Section page, String title, Predicate<Library.Found> which) {
        ViewGroup group = null;
        for (Library.Found file : app.library.lastScan()) {
            if (which.test(file)) {
                group = group != null ? group : Rows.group(page.groups, title);
                boolean addon = file.kind().equals(UPDATE) || file.kind().equals(DLC);
                String of = app.library.games().contains(file.title()) ? app.library.name(file.title()) : "a game you have not added";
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
        if (file.path.equals(app.library.path(file.title(), file.kind()))) {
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
            app.message(file.name(), file.error() + "\n\nGames have to be decrypted copies.\n\n" + file.path);
        } else if (addon && !app.library.games().contains(file.title())) {
            app.message(file.name(), "Its game is not in the app.library.\n\n" + file.path);
        } else if (file.path.equals(app.library.path(file.title(), kind))) {
            app.message(addon ? app.library.name(file.title()) : file.name(), "In use:\n" + file.path);
        } else {
            String about = addon ? kind.equals(UPDATE) && !file.fits() ? "The one-screen layout is made for the game without this update. With it, the picture may be 5:3 and have the glow again." : ""
                    : file.layout() ? "" : "Hingeless has no layout for this game yet, and it was not tested. It shows the top screen, and the left trigger shows the bottom one.";
            Rows.show(new AlertDialog.Builder(app).setTitle(addon ? "Use this file?" : file.layout() ? "Use this file for the game?" : "Add it anyway?")
                    .setMessage((about.isEmpty() ? "" : about + "\n\n") + file.path)
                    .setPositiveButton(addon || file.layout() ? "Use it" : "Add it", (dialog, which) -> {
                        if (addon) {
                            app.library.set(file.title(), kind, file.path);
                            page.refresh();
                        } else {
                            app.work("Game file", progress -> {
                                app.library.add(file.path);
                                return null;
                            });
                        }
                    })
                    .setNegativeButton(android.R.string.cancel, null));
        }
    }

    /** Fill in what an earlier version did not ask of a game's file, and look for new files. */
    void complete() {
        List<String> incomplete = new ArrayList<>();
        for (String title : app.library.games()) {
            if (app.library.incomplete(title)) {
                incomplete.add(app.library.path(title, GAME));
            }
        }
        boolean folders = !app.library.folders(Library.GAME_FOLDERS).isEmpty() || !app.library.folders(Library.ADDON_FOLDERS).isEmpty();
        if (!incomplete.isEmpty() || folders) {
            new Thread(() -> {
                for (String path : incomplete) {
                    try {
                        app.library.add(path);
                    } catch (IOException e) {
                        Log.w("Hingeless", e);
                    }
                }
                try {
                    if (folders) {
                        app.library.scan(app.storage.data(), status -> { });
                    }
                } catch (IOException e) {
                    Log.w("Hingeless", e);
                }
                app.runOnUiThread(app::refresh);
            }).start();
        }
    }
}

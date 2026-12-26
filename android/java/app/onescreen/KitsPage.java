package app.onescreen;

import android.app.AlertDialog;
import android.view.ViewGroup;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

import org.json.JSONObject;

/** Kits, which make games play on one screen. */
final class KitsPage {
    private final MainActivity app;

    KitsPage(MainActivity app) {
        this.app = app;
    }

    void kitsPage() {
        new Section(app, "Kits", "A kit puts one game on one screen. It has no game in it", page -> {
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
                            () -> app.message(kit.name, "By " + kit.author + ", version " + kit.version + "\n\nFor title ID " + String.join(", ", kit.titles)));
                }
            }
        }).show();
    }

    private static String about(Library.Kit kit) {
        return "By " + kit.author + "  ·  version " + kit.version;
    }

    private void pickKit(Section page) {
        app.choose("Kit", path -> {
            Library.Kit kit;
            try {
                kit = new Library.Kit((JSONObject) Native.ask("check_kit", "path", path));
            } catch (IOException e) {
                app.message("This kit cannot be used", e.getMessage());
                return;
            }
            Library.Kit now = Library.kit(kit.titles.get(0));
            Rows.show(new AlertDialog.Builder(app).setTitle("Install the kit for " + kit.name + "?")
                    .setMessage("By " + kit.author + ", version " + kit.version
                            + (now != null ? "\n\nIt goes before the one there is now, by " + now.author + ", version " + now.version + "." : "")
                            + "\n\nA kit can change how its game runs, but not the other games or your files.")
                    .setPositiveButton("Install", (dialog, which) -> changeKits(page, "Install a kit", "install_kit", "path", path))
                    .setNegativeButton(android.R.string.cancel, null));
        }, "toml");
    }

    private void removeKit(Section page, Library.Kit kit) {
        String name = kit.error.isEmpty() ? kit.name : kit.file;
        Rows.show(new AlertDialog.Builder(app).setTitle(name)
                .setMessage((kit.error.isEmpty() ? about(kit) + "\n\nFor title ID " + String.join(", ", kit.titles) : kit.error)
                        + "\n\nWithout it, the game goes back to the built-in kit if there is one. The game and its saves stay.")
                .setPositiveButton("Remove", (dialog, which) -> changeKits(page, "Remove a kit", "remove_kit", "name", kit.file))
                .setNegativeButton(android.R.string.cancel, null));
    }

    /** Then look at the folders again, as a new kit may have its game waiting there. */
    private void changeKits(Section page, String heading, String operation, String key, String value) {
        if (app.storage.missing()) {
            app.message("Game data is missing", "Insert the SD card it is on, or choose another location under Saves and storage.");
            return;
        }
        Work.run(app, heading, status -> {
            Native.ask(operation, "data", app.storage.data().getPath(), key, value);
            Library.loadKits(app.storage.data());
            app.library.forgetScan();
            List<String> added = app.library.folders(Library.GAME_FOLDERS).isEmpty() ? new ArrayList<>() : app.library.scan(app.storage.data(), status);
            return added.isEmpty() ? null : "Added to your library:\n" + String.join("\n", added);
        }, () -> {
            page.refill();
            app.refresh();
        });
    }
}

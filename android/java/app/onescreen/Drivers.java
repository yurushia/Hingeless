package app.onescreen;

import android.app.AlertDialog;

import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** GPU drivers, installed and chosen here. */
final class Drivers {
    /** The chosen one's name. With a title ID in front it is that game's own choice. */
    static final String DRIVER = "driver";

    private final MainActivity app;
    private final File drivers;

    Drivers(MainActivity app) {
        this.app = app;
        drivers = new File(app.getFilesDir(), "drivers");
    }

    /** For one game, or for all with null. Without a name it is the system's own driver. */
    private void setDriver(String title, String name) {
        app.prefs.edit().putString(title != null ? title + "/" + DRIVER : DRIVER, name != null ? name : "").apply();
        app.refresh();
    }

    /** What a game uses, or what all share with null. */
    File driver(String title) {
        String shared = app.prefs.getString(DRIVER, "");
        String name = title != null ? app.prefs.getString(title + "/" + DRIVER, shared) : shared;
        File driver = !name.isEmpty() ? new File(drivers, name) : null;
        return driver != null && Files.library(driver) != null ? driver : null;
    }

    void chooseDriver(String title) {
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
        boolean own = title == null || app.prefs.contains(title + "/" + DRIVER);
        List<String> labels = new ArrayList<>(names);
        labels.add(0, "System driver");
        // A game can also leave it to the settings all games share.
        int before = title != null ? 2 : 1;
        if (title != null) {
            labels.add(0, "Shared setting (" + (shared != null ? shared.getName() : "system driver") + ")");
        }
        int checked = !own ? 0 : current != null ? names.indexOf(current.getName()) + before : before - 1;
        AlertDialog.Builder dialog = new AlertDialog.Builder(app).setTitle("GPU driver")
                .setSingleChoiceItems(labels.toArray(new String[0]), checked, (chosen, which) -> {
                    chosen.dismiss();
                    if (which < before - 1) {
                        app.prefs.edit().remove(title + "/" + DRIVER).apply();
                        app.refresh();
                    } else {
                        setDriver(title, which < before ? null : names.get(which - before));
                    }
                })
                .setPositiveButton("Install ZIP", (chosen, which) -> app.choose("Turnip or Adreno driver ZIP",
                        path -> app.work("GPU driver", progress -> {
                            String name = Files.installDriver(new File(path), drivers);
                            app.prefs.edit().putString(title != null ? title + "/" + DRIVER : DRIVER, name).apply();
                            return "Installed and selected " + name + (title != null ? " for " + app.library.name(title) : " for all games");
                        }), "zip"))
                .setNegativeButton(android.R.string.cancel, null);
        if (current != null) {
            dialog.setNeutralButton("Delete current", (chosen, which) -> app.work("GPU driver", progress -> {
                Files.delete(current);
                return "Deleted " + current.getName() + ". Games that used it go back to the system driver.";
            }));
        }
        Rows.show(dialog);
    }
}

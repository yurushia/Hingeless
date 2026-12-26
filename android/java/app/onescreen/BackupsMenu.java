package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.text.format.Formatter;
import android.view.ViewGroup;

import java.io.File;
import java.text.DateFormat;
import java.util.Date;
import java.util.List;
import java.util.Set;
import java.util.function.BooleanSupplier;

/** Save backups, from the launcher. */
final class BackupsMenu extends Page {
    private final File data;
    /** The game that goes back to a backup, and the folders of its saves. */
    private final String name;
    private final Set<String> saves;
    /** Whether no game is open, with a message when one is. */
    private final BooleanSupplier closed;

    BackupsMenu(Activity activity, File data, String name, Set<String> saves, BooleanSupplier closed) {
        super(activity);
        this.data = data;
        this.name = name;
        this.saves = saves;
        this.closed = closed;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        header("Save backups", "Hingeless also makes one at each start and keeps the newest " + Files.BACKUPS,
                "Back up now", this::backUp);
        fill();
    }

    private void backUp() {
        Work.run(activity, "Save backups", status -> Files.backUp(data) ? "Your saves are backed up."
                : "Nothing changed since your last backup, so it was kept.", () -> rebuild(this::fill));
    }

    private void fill() {
        ViewGroup group = Rows.group(groups, "Backups");
        List<File> backups = Files.backups(data);
        if (backups.isEmpty()) {
            row(group, "No backups yet", "Save in the game first", this::backUp);
        }
        for (File backup : backups) {
            String when = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(new Date(backup.lastModified()));
            row(group, when, Formatter.formatShortFileSize(activity, backup.length()), () -> restore(backup, when));
        }
    }

    private void restore(File backup, String when) {
        if (!closed.getAsBoolean()) {
            return;
        }
        Rows.show(new AlertDialog.Builder(activity).setTitle("Go back to this backup?")
                .setMessage(name + " gets its saves from " + when + ". Your other games keep theirs. The current saves are backed up first.")
                .setPositiveButton("Restore", (dialog, which) -> Work.run(activity, "Save backups", status -> {
                    Files.replaceSaves(backup, data, saves);
                    return "Restored. Start the game to load them.";
                }, () -> rebuild(this::fill)))
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
    }
}

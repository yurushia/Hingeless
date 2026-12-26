package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.view.ViewGroup;

import org.json.JSONArray;
import org.json.JSONObject;

import java.text.DateFormat;
import java.util.Date;

/** SMT IV's save backups, with what is in each slot, from the launcher and during play. */
final class Smt4Backups extends Page {
    private final Smt4 engine;
    /** Runs after a restore. The paused game only swaps the saves when it restarts. */
    private final Runnable restored;
    private JSONArray backups = new JSONArray();

    Smt4Backups(Activity activity, Smt4 engine, Runnable restored) {
        super(activity);
        this.engine = engine;
        this.restored = restored;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        header("Save backups", "Hingeless also makes one at each start and keeps the newest 50",
                "Back up now", () -> load(true));
    }

    /** The progress has to open after the page, or it ends up behind it. */
    @Override
    public void show() {
        super.show();
        load(false);
    }

    /** Checks every copy, so it can take a moment. */
    private void load(boolean create) {
        Work.run(activity, "Save backups", status -> {
            String text = null;
            if (create) {
                // The engine returns the last backup again when it still matches.
                text = backups.toString().contains((String) engine.call("backup"))
                        ? "Nothing changed since your last backup, so it was kept." : "Your saves are backed up.";
            }
            backups = (JSONArray) engine.call("backups");
            return text;
        }, () -> rebuild(this::fill));
    }

    private void fill() {
        ViewGroup group = Rows.group(groups, "Backups");
        if (backups.length() == 0) {
            row(group, "No backups yet", "Save in the game first", () -> load(false));
        }
        for (int i = 0; i < backups.length(); i++) {
            JSONObject backup = backups.optJSONObject(i);
            String id = backup.optString("id");
            // The name starts with the time in nanoseconds.
            String when = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT)
                    .format(new Date(Long.parseLong(id.substring(0, id.indexOf('-'))) / 1_000_000));
            JSONArray slots = backup.optJSONArray("slots");
            String detail = slots == null ? "Damaged" : "1: " + slots.optString(0) + "  ·  2: " + slots.optString(1);
            row(group, when, detail, () -> {
                if (slots == null) {
                    Rows.message(activity, "This backup is damaged", "It cannot be restored. Your current saves are not affected.");
                } else {
                    restore(id, when);
                }
            });
        }
    }

    private void restore(String id, String when) {
        Rows.show(new AlertDialog.Builder(activity).setTitle("Go back to this backup?")
                .setMessage("Both save slots become the ones from " + when + ". The current saves are backed up first."
                        + (engine.running ? "\n\nThe game restarts. Progress since your last save in the game is lost." : ""))
                .setPositiveButton("Restore", (dialog, which) -> {
                    boolean[] done = {false};
                    Work.run(activity, "Save backups", status -> {
                        engine.call("restore", "id", id);
                        done[0] = true;
                        return engine.running ? null : "Restored. Start the game to load them.";
                    }, () -> {
                        if (done[0]) {
                            dismiss();
                            restored.run();
                        }
                    });
                })
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
    }
}

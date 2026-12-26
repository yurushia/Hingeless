package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;

/** The narrow menu beside a paused game. Each engine's menu adds rows of its own. */
abstract class Paused extends Page {
    final Hotkey hotkey;
    ViewGroup rows;
    Options options;

    Paused(Activity activity, Hotkey hotkey) {
        super(activity);
        this.hotkey = hotkey;
    }

    @Override
    int layout() {
        return R.layout.paused;
    }

    @Override
    String[] keys() {
        return new String[] {"A", "Select", "B", "Resume"};
    }

    /** With the settings behind one row, which opens a page. */
    void fill(Options options, String name, Runnable middle, Runnable end) {
        this.options = options;
        rows = Rows.group(groups, "");
        ((LinearLayout) rows).setShowDividers(LinearLayout.SHOW_DIVIDER_NONE);
        item("Resume", this::cancel);
        middle.run();
        item("Settings", () -> new Section(activity, "Settings", "For " + name + " only", page -> options.pages(Rows.group(page.groups, ""))).show());
        end.run();
        findViewById(R.id.outside).setOnClickListener(view -> cancel());
        Rows.focus(first());
    }

    TextView item(String title, Runnable action) {
        return Rows.row(rows, title, action);
    }

    void confirm(String title, String action, Runnable done) {
        Rows.show(new AlertDialog.Builder(activity).setTitle(title).setMessage("Progress since your last save in the game is lost.")
                .setPositiveButton(action, (dialog, which) -> done.run())
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
    }

    /** When the player goes on, after a change that only a restart shows. */
    void leave(Runnable resume, Runnable restart) {
        if (options == null || !options.restart) {
            resume.run();
            return;
        }
        options.restart = false;
        Rows.show(new AlertDialog.Builder(activity).setTitle("Restart now?")
                .setMessage("Some changes only show after a restart. Progress since your last save in the game is lost.")
                .setPositiveButton("Later", (dialog, which) -> resume.run())
                .setNegativeButton("Restart", (dialog, which) -> restart.run())
                .setOnCancelListener(dialog -> resume.run()));
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setCanceledOnTouchOutside(false);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (hotkey.pressed(event)) {
            cancel();
            return true;
        }
        return super.dispatchKeyEvent(event);
    }
}

package app.onescreen;

import android.app.AlertDialog;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.ViewGroup;

import java.io.IOException;
import java.util.function.IntConsumer;

/** The menu beside the paused SMT IV. It answers with the key src/desktop/menu.rs waits for. */
final class Smt4Menu extends Paused {
    private static final int RESUME = KeyEvent.KEYCODE_F5;
    private static final int RESTART = KeyEvent.KEYCODE_F9;
    private static final int QUIT = KeyEvent.KEYCODE_F10;

    private final Smt4Activity game;
    private final Smt4 engine;
    /** The game cannot continue, because files it uses are gone. */
    private boolean restartOnly;
    private int answer = RESUME;

    Smt4Menu(Smt4Activity activity, Smt4 engine, Hotkey hotkey, IntConsumer done) {
        super(activity, hotkey);
        game = activity;
        this.engine = engine;
        // However it closes, the game has to continue.
        setOnDismissListener(dialog -> done.accept(answer));
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        fill(new Options(activity, game::data, () -> Smt4.TITLE, game.name() + " only", true), game.name(), () -> {
            item("Save backups", () -> new Smt4Backups(activity, engine, () -> close(RESTART)).show());
            item("Mods and textures", this::mods);
        }, () -> {
            item("Restart", () -> confirm("Restart the game?", "Restart", () -> close(RESTART)));
            // Started from this app, the game quits back to it. Started from a front end, it quits to that.
            if (game.isTaskRoot()) {
                item("Quit to Hingeless", () -> confirm("Quit to Hingeless?", "Quit", () -> {
                    game.toLauncher = true;
                    close(QUIT);
                }));
            }
            item("Quit", () -> confirm("Quit the game?", "Quit", () -> close(QUIT)));
        });
    }

    /** The message has to open after the menu, or it ends up behind it. */
    @Override
    public void show() {
        super.show();
        failure();
    }

    private void mods() {
        new Smt4Mods(activity, engine, must -> {
            options.restart = true;
            restartOnly |= must;
        }).show();
    }

    /** A mod that cannot load must not keep the player out of the game. */
    private void failure() {
        Object reason;
        try {
            reason = engine.call("failure");
        } catch (IOException e) {
            reason = e.getMessage();
        }
        if (reason != null) {
            Rows.show(new AlertDialog.Builder(activity).setTitle("The mods could not be loaded")
                    .setMessage(reason + "\n\nYou can play without mods, or turn one off or remove it.")
                    .setPositiveButton("Mods", (dialog, which) -> mods())
                    .setNegativeButton("Play without mods", (dialog, which) -> close(RESUME)));
        }
    }

    private void close(int with) {
        answer = with;
        dismiss();
    }

    /** Resume, Back and the shortcut all end here. */
    @Override
    public void cancel() {
        if (restartOnly) {
            Rows.show(new AlertDialog.Builder(activity).setTitle("The game restarts now")
                    .setMessage("Files it was using were removed.").setCancelable(false)
                    .setPositiveButton("Restart", (dialog, which) -> close(RESTART)));
            return;
        }
        leave(() -> close(RESUME), () -> close(RESTART));
    }
}

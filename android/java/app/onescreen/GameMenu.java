package app.onescreen;

import android.os.Bundle;
import android.text.format.DateUtils;
import android.widget.TextView;

import java.io.File;
import java.util.function.IntConsumer;

/** The menu beside the paused game. It answers with one of Native's commands. */
final class GameMenu extends Paused {
    private final GameActivity game;
    private int answer = Native.RESUME;

    GameMenu(GameActivity activity, Hotkey hotkey, IntConsumer done) {
        super(activity, hotkey);
        game = activity;
        // However it closes, the game has to continue.
        setOnDismissListener(dialog -> done.accept(answer));
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        fill(new Options(activity, game::data, game::title, game.name() + " only", true), game.name(), () -> {
            item("Quick save", () -> close(Native.QUICK_SAVE));
            File saved = Library.quickSave(game.data(), game.title());
            TextView when = item("Quick load", () -> {
                if (saved.isFile()) {
                    confirm("Load the quick save?", "Load", () -> close(Native.QUICK_LOAD));
                }
            });
            boolean now = System.currentTimeMillis() - saved.lastModified() < DateUtils.MINUTE_IN_MILLIS;
            when.setText(!saved.isFile() ? "None yet" : now ? "Just now" : DateUtils.getRelativeTimeSpanString(saved.lastModified(), System.currentTimeMillis(),
                    DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE));
            item("Show bottom screen", () -> close(Native.BOTTOM));
            item("Mods and textures", () ->
                    new ModsMenu(activity, game.data(), game.title(), game.name(), true, () -> options.restart = true).show());
        }, () -> {
            item("Restart", () -> confirm("Restart the game?", "Restart", () -> close(Native.RESTART)));
            // Started from this app, the game quits back to it. Started from a front end, it quits to that.
            if (game.isTaskRoot()) {
                item("Quit to Hingeless", () -> confirm("Quit to Hingeless?", "Quit", () -> {
                    game.toLauncher();
                    close(Native.QUIT);
                }));
            }
            item("Quit", () -> confirm("Quit the game?", "Quit", () -> close(Native.QUIT)));
        });
    }

    private void close(int with) {
        answer = with;
        dismiss();
    }

    /** Resume, Back and the shortcut all end here. */
    @Override
    public void cancel() {
        leave(() -> close(Native.RESUME), () -> close(Native.RESTART));
    }
}

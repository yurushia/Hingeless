package app.onescreen;

import android.app.Activity;
import android.view.KeyEvent;
import android.widget.TextView;

import java.util.function.Consumer;

/** All that belongs to one game: its settings, mods, saves and files. */
final class GamePage extends Section {
    private final Library library;
    private final Runnable play;
    /** The game it is about. */
    private final String title;

    GamePage(Activity activity, Library library, Runnable play, Consumer<Section> fill) {
        super(activity, "", "", fill);
        this.library = library;
        this.play = play;
        title = library.chosen();
    }

    @Override
    void head() {
        header(library.name(title), "", "Play", play);
        look();
    }

    @Override
    String[] keys() {
        return new String[] {"A", "Select", "B", "Back", "Start", "Play"};
    }

    private void look() {
        TextView hint = findViewById(R.id.hint);
        boolean ready = library.file(title, Library.GAME) != null;
        hint.setText(!ready ? "Its game file is missing. Choose it again under Game files."
                : library.history(title) + (library.hasLayout(title) ? "" : "\nNo one-screen layout for this version yet"));
        hint.setTextColor(activity.getColor(ready ? R.color.muted : R.color.warning));
    }

    @Override
    void refresh() {
        if (!library.games().contains(title)) {
            dismiss();
            return;
        }
        super.refresh();
        look();
    }

    /** Start plays from anywhere, as in the library. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getKeyCode() == KeyEvent.KEYCODE_BUTTON_START) {
            if (event.getAction() == KeyEvent.ACTION_UP && !event.isCanceled()) {
                play.run();
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }
}

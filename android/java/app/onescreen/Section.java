package app.onescreen;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

/** One page of settings, from the library and during play. */
class Section extends Page {
    private final String title;
    private final String hint;
    private final Consumer<Section> fill;
    private final List<Runnable> details = new ArrayList<>();

    Section(Activity activity, String title, String hint, Consumer<Section> fill) {
        super(activity);
        this.title = title;
        this.hint = hint;
        this.fill = fill;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        head();
        fill.accept(this);
        Rows.focus(first());
    }

    void head() {
        header(title, hint, null, null);
    }

    /** The detail is written again whenever something may have changed it. */
    void row(ViewGroup group, String title, Runnable action, Consumer<TextView> detail) {
        TextView view = Rows.row(group, title, action);
        details.add(() -> detail.accept(view));
        detail.accept(view);
    }

    /** Again from nothing, for a page whose rows themselves changed. */
    void refill() {
        groups.removeAllViews();
        details.clear();
        fill.accept(this);
        Rows.focus(first());
    }

    void refresh() {
        details.forEach(Runnable::run);
    }

    /** Back from a question, a file browser or Android's settings. */
    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            refresh();
        }
    }
}

package app.onescreen;

import android.app.Activity;
import android.app.Dialog;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.Button;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;

/**
 * A full screen of rows. On a wide screen, several groups of them take turns, with their names on the left. B goes back,
 * L and R go to the previous and next group.
 */
abstract class Page extends Dialog {
    final Activity activity;
    ViewGroup groups;
    /** The groups' names, or null in a layout that has them below each other. */
    private ViewGroup tabs;
    private int tab;

    Page(Activity activity) {
        super(activity, R.style.Menu);
        this.activity = activity;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(layout());
        getWindow().setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
        WindowInsetsController bars = getWindow().getInsetsController();
        if (bars != null) {
            bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            bars.hide(WindowInsets.Type.systemBars());
        }
        groups = findViewById(R.id.groups);
        tabs = findViewById(R.id.tabs);
        groups.setOnHierarchyChangeListener(new ViewGroup.OnHierarchyChangeListener() {
            @Override
            public void onChildViewAdded(View parent, View child) {
                arrange();
            }

            @Override
            public void onChildViewRemoved(View parent, View child) {
                arrange();
            }
        });
        View back = findViewById(R.id.back);
        if (back != null) {
            // An ImageButton forgets what its layout says about this. B does the same.
            back.setFocusable(false);
            back.setOnClickListener(view -> dismiss());
        }
    }

    int layout() {
        return R.layout.menu;
    }

    /** With one main button, or none for null. */
    void header(String title, String hint, String button, Runnable action) {
        ((TextView) findViewById(R.id.heading)).setText(title);
        ((TextView) findViewById(R.id.hint)).setText(hint);
        Button main = findViewById(R.id.play);
        main.setVisibility(button != null ? View.VISIBLE : View.GONE);
        if (button != null) {
            main.setText(button);
            main.setOnClickListener(view -> action.run());
            Rows.focus(main);
        }
    }

    static void row(ViewGroup group, String title, String detail, Runnable action) {
        Rows.row(group, title, action).setText(detail);
    }

    /** What the buttons do here, as a button and its use in turn. */
    String[] keys() {
        return groups.getChildCount() > 1 ? new String[] {"A", "Select", "L R", "Section", "B", "Back"} : new String[] {"A", "Select", "B", "Back"};
    }

    // ---- Groups ----

    private boolean tabbed() {
        return tabs != null && groups.getChildCount() > 1;
    }

    private int shown() {
        return Math.max(0, Math.min(tab, groups.getChildCount() - 1));
    }

    /** After groups came or went. */
    private void arrange() {
        Pad.keys(findViewById(R.id.keys), keys());
        int count = groups.getChildCount();
        if (tabs != null) {
            tabs.removeAllViews();
            tabs.setVisibility(tabbed() ? View.VISIBLE : View.GONE);
        }
        for (int i = 0; i < count; i++) {
            TextView title = groups.getChildAt(i).findViewById(R.id.title);
            title.setVisibility(tabbed() || count == 1 ? View.GONE : View.VISIBLE);
            if (tabbed()) {
                TextView name = (TextView) getLayoutInflater().inflate(R.layout.tab, tabs, false);
                int at = i;
                name.setText(title.getText());
                name.setOnClickListener(view -> {
                    open(at);
                    first().requestFocus();
                });
                name.setOnFocusChangeListener((view, on) -> {
                    if (on) {
                        open(at);
                    }
                });
                tabs.addView(name);
            }
        }
        look();
    }

    private void open(int at) {
        if (at != shown()) {
            tab = at;
            look();
            ((View) groups.getParent()).scrollTo(0, 0);
        }
    }

    private void look() {
        for (int i = 0; i < groups.getChildCount(); i++) {
            groups.getChildAt(i).setVisibility(!tabbed() || i == shown() ? View.VISIBLE : View.GONE);
            if (tabbed()) {
                tabs.getChildAt(i).setSelected(i == shown());
            }
        }
    }

    /** Those of the groups that show. */
    private List<View> rows() {
        List<View> rows = new ArrayList<>();
        for (int i = 0; i < groups.getChildCount(); i++) {
            ViewGroup group = groups.getChildAt(i).findViewById(R.id.rows);
            for (int j = 0; groups.getChildAt(i).getVisibility() == View.VISIBLE && j < group.getChildCount(); j++) {
                rows.add(group.getChildAt(j));
            }
        }
        return rows;
    }

    /** What is highlighted at the start. */
    View first() {
        List<View> rows = rows();
        return rows.isEmpty() ? groups : rows.get(0);
    }

    /** Build the rows again and keep the highlight where it was. */
    void rebuild(Runnable fill) {
        int focused = rows().indexOf(getCurrentFocus());
        groups.removeAllViews();
        fill.run();
        List<View> rows = rows();
        Rows.focus(focused < 0 || rows.isEmpty() ? findViewById(R.id.play) : rows.get(Math.min(focused, rows.size() - 1)));
    }

    private void step(int by) {
        int from = shown();
        for (int i = 0; !tabbed() && i < groups.getChildCount(); i++) {
            from = groups.getChildAt(i).hasFocus() ? i : from;
        }
        int to = Math.max(0, Math.min(from + by, groups.getChildCount() - 1));
        open(to);
        tab = to;
        ((ViewGroup) groups.getChildAt(to).findViewById(R.id.rows)).getChildAt(0).requestFocusFromTouch();
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int key = event.getKeyCode();
        boolean shoulder = key == KeyEvent.KEYCODE_BUTTON_L1 || key == KeyEvent.KEYCODE_BUTTON_R1;
        // Left always leads to the name of the group that shows, not to the nearest one, which would open that.
        boolean across = tabbed() && (key == KeyEvent.KEYCODE_DPAD_LEFT && groups.hasFocus() || key == KeyEvent.KEYCODE_DPAD_RIGHT && tabs.hasFocus());
        if (groups.getChildCount() == 0 || !shoulder && !across) {
            return super.dispatchKeyEvent(event);
        }
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            if (shoulder) {
                step(key == KeyEvent.KEYCODE_BUTTON_L1 ? -1 : 1);
            } else {
                (groups.hasFocus() ? tabs.getChildAt(shown()) : first()).requestFocus();
            }
        }
        return true;
    }
}

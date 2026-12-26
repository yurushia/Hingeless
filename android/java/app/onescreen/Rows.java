package app.onescreen;

import android.app.AlertDialog;
import android.content.Context;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

/** The rows every page is made of. */
final class Rows {
    private Rows() {
    }

    static ViewGroup group(ViewGroup groups, String title) {
        View group = LayoutInflater.from(groups.getContext()).inflate(R.layout.group, groups, false);
        ((TextView) group.findViewById(R.id.title)).setText(title);
        groups.addView(group);
        return group.findViewById(R.id.rows);
    }

    /** Add a row and return the text that says how things stand. */
    static TextView row(ViewGroup group, String title, Runnable action) {
        View row = LayoutInflater.from(group.getContext()).inflate(R.layout.row, group, false);
        ((TextView) row.findViewById(R.id.title)).setText(title);
        row.setFocusable(true);
        row.setOnClickListener(view -> action.run());
        group.addView(row);
        return row.findViewById(R.id.detail);
    }

    /** After a touch, Android highlights nothing and ignores A until the D-pad moves. Start on this view instead. */
    static void focus(View view) {
        view.post(view::requestFocusFromTouch);
    }

    static void message(Context context, String title, String text) {
        show(new AlertDialog.Builder(context).setTitle(title).setMessage(text).setPositiveButton(android.R.string.ok, null));
    }

    static AlertDialog show(AlertDialog.Builder builder) {
        return show(builder, AlertDialog.BUTTON_POSITIVE);
    }

    /** Android would focus the message, which shows nothing. Highlight the list or a button. */
    static AlertDialog show(AlertDialog.Builder builder, int button) {
        AlertDialog dialog = builder.show();
        View first = dialog.getListView() != null ? dialog.getListView() : dialog.getButton(button);
        if (first != null) {
            focus(first);
        }
        return dialog;
    }
}

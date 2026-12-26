package app.onescreen;

import android.app.AlertDialog;
import android.content.Context;
import android.view.KeyEvent;
import android.view.View;
import android.widget.TextView;

import java.util.Set;
import java.util.TreeSet;
import java.util.function.Consumer;

/** Records the buttons for the in-game menu: hold them together, then let go. */
final class HotkeySetup extends AlertDialog {
    private final Consumer<String> done;
    private final View view = View.inflate(getContext(), R.layout.pad, null);
    private final Set<Integer> held = new TreeSet<>();
    private final Set<Integer> chosen = new TreeSet<>();

    HotkeySetup(Context context, Consumer<String> done) {
        super(context);
        this.done = done;
        setTitle("Menu shortcut");
        setView(view);
        setButton(BUTTON_NEGATIVE, context.getText(android.R.string.cancel), (OnClickListener) null);
        view.findViewById(R.id.progress).setVisibility(View.GONE);
        show("Hold two or more buttons", "Then let go to save them.");
    }

    private void show(String prompt, String note) {
        ((TextView) view.findViewById(R.id.prompt)).setText(prompt);
        ((TextView) view.findViewById(R.id.action)).setText("Opens this menu while you play");
        ((TextView) view.findViewById(R.id.note)).setText(note);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int key = event.getKeyCode();
        if (!Pad.button(key) || !Pad.is(event.getDeviceId())) {
            return super.dispatchKeyEvent(event);
        }
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            if (event.getRepeatCount() == 0) {
                held.add(key);
                chosen.add(key);
                show(Hotkey.names(chosen), "Let go to save.");
            }
        } else if (held.remove(key) && held.isEmpty()) {
            if (chosen.size() < 2) {
                // One button alone would open the menu during normal play.
                show("Hold two or more buttons", "One button is not enough. Press them together.");
            } else {
                dismiss();
                done.accept(Hotkey.text(chosen));
            }
            chosen.clear();
        }
        return true;
    }
}

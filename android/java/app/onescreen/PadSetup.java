package app.onescreen;

import android.app.AlertDialog;
import android.content.Context;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.widget.TextView;

import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.stream.Collectors;

/** Asks for each control in turn. The first controller to answer is the one being set up. */
final class PadSetup extends AlertDialog {
    private final Map<String, Pad.Control> answers = new LinkedHashMap<>();
    private final Consumer<String> done;
    private final View view = View.inflate(getContext(), R.layout.pad, null);
    private final Set<Integer> held = new HashSet<>();
    private InputDevice device;
    /** The axis that gave the last answer, until it returns. */
    private int moved = -1;
    private int step;
    /** The button going down. It counts once it comes up again, unless it is held to skip. */
    private int pressed = -1;

    PadSetup(Context context, Consumer<String> done) {
        super(context);
        this.done = done;
        setTitle("Controller setup");
        setView(view);
        setButton(BUTTON_NEGATIVE, context.getText(android.R.string.cancel), (OnClickListener) null);
        setButton(BUTTON_NEUTRAL, "Skip", (OnClickListener) null);
        setButton(BUTTON_POSITIVE, "Finish", (OnClickListener) null);
        setCanceledOnTouchOutside(false);
    }

    @Override
    public void show() {
        super.show();
        // Set here, or the dialog would close after each press.
        getButton(BUTTON_NEUTRAL).setOnClickListener(button -> next());
        getButton(BUTTON_POSITIVE).setOnClickListener(button -> finish());
        ask();
    }

    private void ask() {
        Pad.Control now = Pad.Control.values()[step];
        ((TextView) view.findViewById(R.id.prompt)).setText(now.prompt);
        ((TextView) view.findViewById(R.id.action)).setText(now.action);
        ((TextView) view.findViewById(R.id.progress)).setText((step + 1) + " of " + Pad.Control.values().length
                + (device != null ? "  ·  " + device.getName() : ""));
        say("Hold any button to skip this one.\nPress two at once to finish early.");
        getButton(BUTTON_POSITIVE).setEnabled(!answers.isEmpty());
    }

    private void say(String text) {
        ((TextView) view.findViewById(R.id.note)).setText(text);
    }

    private void next() {
        if (++step == Pad.Control.values().length) {
            finish();
        } else {
            ask();
        }
    }

    private void finish() {
        dismiss();
        if (!answers.isEmpty()) {
            done.accept(answers.entrySet().stream().map(answer -> answer.getValue().bit + ":" + answer.getKey()).collect(Collectors.joining(",")));
        }
    }

    private void answer(String input) {
        Pad.Control owner = answers.get(input);
        if (owner != null) {
            say("Already used for \"" + owner.prompt + "\". Try another, or hold any button to skip.");
            return;
        }
        answers.put(input, Pad.Control.values()[step]);
        next();
    }

    /** Whether an event is from the controller being set up. */
    private boolean ours(int id) {
        if (device == null) {
            device = InputDevice.getDevice(id);
        }
        return device != null && device.getId() == id;
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int button = event.getKeyCode();
        if (!Pad.button(button) || !Pad.is(event.getDeviceId())) {
            // Volume keys, and Back from the system, which cancels.
            return super.dispatchKeyEvent(event);
        }
        if (!ours(event.getDeviceId())) {
            return true;
        }
        if (event.getAction() == KeyEvent.ACTION_UP) {
            held.remove(button);
            if (pressed == button) {
                pressed = -1;
                answer("k" + button);
            }
        } else if (event.getRepeatCount() == 0) {
            if (pressed >= 0) {
                finish();
            } else if (held.isEmpty() && moved < 0) {
                // A trigger that also reports as an axis has already answered.
                pressed = button;
            }
            held.add(button);
        } else if (pressed == button && event.getEventTime() - event.getDownTime() >= 1000) {
            pressed = -1;
            next();
        }
        return true;
    }

    /** Triggers and D-pads that report as axes. The sticks need no setup. */
    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_CLASS_JOYSTICK) || event.getActionMasked() != MotionEvent.ACTION_MOVE) {
            return super.dispatchGenericMotionEvent(event);
        }
        if (!ours(event.getDeviceId())) {
            return true;
        }
        for (InputDevice.MotionRange range : device.getMotionRanges()) {
            int axis = range.getAxis();
            boolean hat = axis == MotionEvent.AXIS_HAT_X || axis == MotionEvent.AXIS_HAT_Y;
            if (!hat && range.getMin() < 0) {
                continue;
            }
            float value = event.getAxisValue(axis);
            if (moved == axis && Math.abs(value) < 0.3f) {
                moved = -1;
            } else if (moved < 0 && held.isEmpty() && Math.abs(value) > 0.7f) {
                moved = axis;
                answer((value < 0 ? "-a" : "+a") + axis);
            }
        }
        return true;
    }
}

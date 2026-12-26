package app.onescreen;

import android.graphics.Typeface;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.view.View;
import android.widget.TextView;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;

import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

/** A controller as the 3DS's buttons. An input is "k96" for a key, or "+a17" for an axis pushed one way. */
final class Pad {
    /** The setting that holds the player's own setup, as "bit:input" with commas between. */
    static final String KEY = "pad";
    /** Whether A, B, X and Y go by where they are on the 3DS, not by what is printed on them. */
    static final String BY_POSITION = "buttons_by_position";

    /** The console's buttons by their bits, and one of ours. */
    enum Control {
        A(0x1, "Press A", "Confirm", "k96"),
        B(0x2, "Press B", "Back", "k97"),
        X(0x400, "Press X", "Unit list and other extras", "k99"),
        Y(0x800, "Press Y", "Enemy range", "k100"),
        L(0x200, "Press L", "Left shoulder button", "k102"),
        R(0x100, "Press R", "Right shoulder button", "k103"),
        START(0x8, "Press Start", "Start", "k108"),
        SELECT(0x4, "Press Select", "Select", "k109"),
        UP(0x40, "Press up on the D-pad", "Up", "k19", "-a16"),
        DOWN(0x80, "Press down on the D-pad", "Down", "k20", "+a16"),
        LEFT(0x20, "Press left on the D-pad", "Left", "k21", "-a15"),
        RIGHT(0x10, "Press right on the D-pad", "Right", "k22", "+a15"),
        BOTTOM(0x1000, "Press the left trigger", "Shows the whole bottom screen", "k104", "+a17", "+a23", "k107");

        final int bit;
        final String prompt;
        final String action;
        final String[] standard;

        Control(int bit, String prompt, String action, String... standard) {
            this.bit = bit;
            this.prompt = prompt;
            this.action = action;
            this.standard = standard;
        }
    }

    private Map<String, Integer> bits = new HashMap<>();
    private final Set<String> held = new HashSet<>();
    private final float[] sticks = new float[4];

    Pad(GameSettings settings) {
        load(settings);
    }

    void load(GameSettings settings) {
        bits = mapping(settings.get(KEY, ""), settings.get(BY_POSITION, false));
    }

    /** The player's answers alone, as inputs and the bits they stand for. */
    static Map<String, Integer> answers(String setup) {
        Map<String, Integer> chosen = new LinkedHashMap<>();
        for (String pair : setup.split(",")) {
            if (pair.matches("\\d+:(k|[+-]a)\\d+")) {
                chosen.put(pair.substring(pair.indexOf(':') + 1), Integer.valueOf(pair.substring(0, pair.indexOf(':'))));
            }
        }
        return chosen;
    }

    /** The player's answers, and the standard inputs of every control without one. */
    static Map<String, Integer> mapping(String setup, boolean byPosition) {
        Map<String, Integer> chosen = answers(setup);
        Map<String, Integer> all = new HashMap<>();
        for (Control control : Control.values()) {
            if (!chosen.containsValue(control.bit)) {
                Control from = byPosition ? across(control) : control;
                for (String input : from.standard) {
                    all.put(input, control.bit);
                }
            }
        }
        all.putAll(chosen);
        return all;
    }

    /** The control in the same place on a controller whose letters are the other way round. */
    private static Control across(Control control) {
        switch (control) {
            case A:
                return Control.B;
            case B:
                return Control.A;
            case X:
                return Control.Y;
            case Y:
                return Control.X;
            default:
                return control;
        }
    }

    /** Whether an event's device is a controller. */
    static boolean is(int id) {
        InputDevice device = InputDevice.getDevice(id);
        return device != null && !device.isVirtual()
                && (device.supportsSource(InputDevice.SOURCE_GAMEPAD) || device.supportsSource(InputDevice.SOURCE_JOYSTICK));
    }

    /** Whether there is a controller to speak of. */
    /** Say what buttons do, as a button and its use in turn. Without a controller there is nothing to say. */
    static void keys(TextView view, String... keys) {
        SpannableStringBuilder text = new SpannableStringBuilder();
        for (int i = 0; i < keys.length; i += 2) {
            text.append(i == 0 ? "" : "      ").append(keys[i], new StyleSpan(Typeface.BOLD), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            text.setSpan(new ForegroundColorSpan(view.getContext().getColor(R.color.text)), text.length() - keys[i].length(), text.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            text.append("  ").append(keys[i + 1]);
        }
        view.setText(text);
        view.setVisibility(connected() ? View.VISIBLE : View.GONE);
    }

    static boolean connected() {
        for (int id : InputDevice.getDeviceIds()) {
            if (is(id)) {
                return true;
            }
        }
        return false;
    }

    /** Whether a key is a controller's button. Back is Android's own. */
    static boolean button(int key) {
        return KeyEvent.isGamepadButton(key) || key >= KeyEvent.KEYCODE_DPAD_UP && key <= KeyEvent.KEYCODE_DPAD_RIGHT;
    }

    void release() {
        held.clear();
        java.util.Arrays.fill(sticks, 0);
    }

    /** Follow a key. False for one the game has no use for. */
    boolean key(int key, boolean down) {
        String input = "k" + key;
        if (!bits.containsKey(input)) {
            return false;
        }
        hold(input, down);
        return true;
    }

    private void hold(String input, boolean down) {
        if (down) {
            held.add(input);
        } else {
            held.remove(input);
        }
    }

    void axis(int axis, float value) {
        hold("+a" + axis, value > 0.5f);
        hold("-a" + axis, value < -0.5f);
    }

    boolean motion(MotionEvent event) {
        InputDevice device = event.getDevice();
        if (device == null || !event.isFromSource(InputDevice.SOURCE_CLASS_JOYSTICK) || event.getActionMasked() != MotionEvent.ACTION_MOVE) {
            return false;
        }
        for (InputDevice.MotionRange range : device.getMotionRanges()) {
            axis(range.getAxis(), event.getAxisValue(range.getAxis()));
        }
        boolean z = device.getMotionRange(MotionEvent.AXIS_Z) != null && device.getMotionRange(MotionEvent.AXIS_RZ) != null;
        sticks[0] = event.getAxisValue(MotionEvent.AXIS_X);
        sticks[1] = -event.getAxisValue(MotionEvent.AXIS_Y);
        sticks[2] = event.getAxisValue(z ? MotionEvent.AXIS_Z : MotionEvent.AXIS_RX);
        sticks[3] = -event.getAxisValue(z ? MotionEvent.AXIS_RZ : MotionEvent.AXIS_RY);
        return true;
    }

    int buttons() {
        int buttons = 0;
        for (String input : held) {
            buttons |= bits.getOrDefault(input, 0);
        }
        return buttons;
    }

    void send() {
        Native.input(buttons(), sticks[0], sticks[1], sticks[2], sticks[3]);
    }
}

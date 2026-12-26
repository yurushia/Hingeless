package app.onescreen;

import android.content.Context;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.libsdl.app.PadLayout;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Shin Megami Tensei IV. It does not cut up the bottom screen as a layout does. Masakado's engine, in smt4/, redraws the
 * game's interface, so it has a library, an activity and a data folder of its own. This class is the way to it.
 */
final class Smt4 {
    static final String TITLE = "00040000000E5C00";
    static final String NAME = "Shin Megami Tensei IV";
    /** Settings of Hingeless that this engine knows under the same name, and what they are without a choice. */
    private static final String[] SETTINGS = {"resolution", "4", "volume", "100", "mute", "false", "performance_overlay", "false",
            "interpolation", "true", "battle_menu", "true", "free_camera", "true"};
    private static final String[] TEXTS = {"aspect", "16:9", "overlay_position", "bottom-left", "overlay_layout", "vertical",
            "ui_locale", "en", "text_locale", "en"};

    /** The game's launch options, which name its files and folders. See smt4/src/options.rs. */
    private final List<String> arguments;
    /** Called over the paused game, in the game's own process. */
    final boolean running;

    Smt4(List<String> arguments, boolean running) {
        this.arguments = arguments;
        this.running = running;
    }

    /** Its saves, mods and settings, inside the folder for all games' data. */
    static File home(File data) {
        return new File(data, "smt4");
    }

    /** The files are names and values in turn, as MainActivity gives them to every game. */
    static List<String> arguments(File data, List<String> files) {
        String home = home(data).getPath();
        List<String> arguments = new ArrayList<>(Arrays.asList("--data", home, "--saves", home, "--fullscreen"));
        for (String key : new String[] {Library.GAME, Library.UPDATE, Library.DLC}) {
            int at = files.indexOf(key);
            if (at >= 0) {
                arguments.addAll(Arrays.asList("--" + key, files.get(at + 1)));
            }
        }
        return arguments;
    }

    // ---- Settings and controllers, which this engine reads from files of its own ----

    /** Pass on what the player chose in Hingeless. */
    static void configure(File data) throws IOException {
        GameSettings from = new GameSettings(data, TITLE);
        GameSettings to = new GameSettings(home(data));
        for (int i = 0; i < SETTINGS.length; i += 2) {
            pass(from, to, SETTINGS[i], SETTINGS[i + 1], "");
        }
        for (int i = 0; i < TEXTS.length; i += 2) {
            pass(from, to, TEXTS[i], TEXTS[i + 1], "\"");
        }
        for (String item : Overlay.ITEMS) {
            pass(from, to, item, "true", "");
        }
        File setups = new File(home(data), "controllers.txt");
        String text = controllers(from.get(Pad.KEY, ""), from.get(Pad.BY_POSITION, false));
        if (!text.isEmpty()) {
            Files.write(setups, text);
        } else {
            Files.delete(setups);
        }
    }

    private static void pass(GameSettings from, GameSettings to, String key, String standard, String quote) throws IOException {
        String value = from.get(key, standard);
        if (!value.equals(to.get(key, null))) {
            to.set(key, quote + value + quote);
        }
    }

    /** One line for each controller, with SDL's form of the player's setup. Empty for the standard buttons. */
    private static String controllers(String setup, boolean byPosition) {
        StringBuilder text = new StringBuilder();
        if (setup.isEmpty() && !byPosition) {
            return "";
        }
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice device = InputDevice.getDevice(id);
            List<InputDevice.MotionRange> axes = device != null && Pad.is(id) ? PadLayout.axes(device) : new ArrayList<>();
            if (!axes.isEmpty()) {
                List<Integer> numbers = new ArrayList<>();
                List<Boolean> centered = new ArrayList<>();
                for (InputDevice.MotionRange axis : axes) {
                    numbers.add(axis.getAxis());
                    centered.add(axis.getMin() < 0);
                }
                text.append(String.format(Locale.ROOT, "%04x:%04x:%s\t%s\n", device.getVendorId(), device.getProductId(), device.getName(),
                        mapping(setup, byPosition, numbers, centered)));
            }
        }
        return text.toString();
    }

    /** The axes are the controller's, in SDL's order, and whether each rests in its middle, as a stick does. */
    static String mapping(String setup, boolean byPosition, List<Integer> axes, List<Boolean> centered) {
        PadMapping mapping = new PadMapping();
        if (byPosition) {
            mapping.set(PadMapping.Step.A, "b1");
            mapping.set(PadMapping.Step.B, "b0");
            mapping.set(PadMapping.Step.X, "b2");
            mapping.set(PadMapping.Step.Y, "b3");
        }
        for (Map.Entry<String, Integer> answer : Pad.answers(setup).entrySet()) {
            String input = sdl(answer.getKey(), axes, centered);
            for (Pad.Control control : Pad.Control.values()) {
                if (control.bit == answer.getValue() && input != null) {
                    mapping.set(control == Pad.Control.BOTTOM ? PadMapping.Step.TOUCH : PadMapping.Step.valueOf(control.name()), input);
                }
            }
        }
        return mapping.toString();
    }

    /** "k96" as "b0", "+a17" as "a4". Null for what SDL does not have. */
    private static String sdl(String input, List<Integer> axes, List<Boolean> centered) {
        int number = Integer.parseInt(input.replaceAll("\\D", ""));
        if (input.startsWith("k")) {
            int button = PadLayout.button(number);
            return button < 0 ? null : "b" + button;
        }
        boolean up = input.startsWith("+");
        // SDL turns the hat into the buttons of a D-pad.
        if (number == MotionEvent.AXIS_HAT_X) {
            return "b" + PadLayout.button(up ? KeyEvent.KEYCODE_DPAD_RIGHT : KeyEvent.KEYCODE_DPAD_LEFT);
        }
        if (number == MotionEvent.AXIS_HAT_Y) {
            return "b" + PadLayout.button(up ? KeyEvent.KEYCODE_DPAD_DOWN : KeyEvent.KEYCODE_DPAD_UP);
        }
        int at = axes.indexOf(number);
        return at < 0 ? null : (centered.get(at) ? up ? "+" : "-" : "") + "a" + at;
    }

    // ---- The engine. See smt4/src/manage.rs. ----

    /** The game's process has the library already. The launcher needs it for mods and backups. */
    static void load(Context context) throws IOException {
        try {
            System.loadLibrary("SDL3");
            System.loadLibrary("smt4");
            environment("TMPDIR", context.getCacheDir().getPath());
        } catch (UnsatisfiedLinkError e) {
            throw new IOException("This game's engine cannot start on this device.\n\n" + e.getMessage(), e);
        }
    }

    String option(String name) {
        return arguments.get(arguments.indexOf(name) + 1);
    }

    /** The pairs are names and values that belong to this operation. */
    Object call(String operation, Object... pairs) throws IOException {
        try {
            JSONObject request = new JSONObject().put("op", operation).put("running", running)
                    .put("args", new JSONArray(arguments));
            for (int i = 0; i < pairs.length; i += 2) {
                request.put((String) pairs[i], pairs[i + 1]);
            }
            byte[] answer = call(request.toString().getBytes(StandardCharsets.UTF_8));
            JSONObject result = new JSONObject(new String(answer, StandardCharsets.UTF_8));
            if (result.has("error")) {
                throw new IOException(result.getString("error"));
            }
            return result.isNull("value") ? null : result.get("value");
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    private static native byte[] call(byte[] request);

    /** Names and values in turn, for the engine's process environment. */
    static void environment(String... pairs) {
        StringBuilder lines = new StringBuilder();
        for (int i = 0; i < pairs.length; i += 2) {
            lines.append(pairs[i]).append('=').append(pairs[i + 1]).append('\n');
        }
        environment(lines.toString().getBytes(StandardCharsets.UTF_8));
    }

    private static native void environment(byte[] lines);

    /** Files read by the install that is running. */
    static native int progress();

    static native void cancel();
}

package app.onescreen;

import android.view.KeyEvent;

import java.util.Arrays;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Collectors;

/** The controller buttons that open the menu during play. Start and Select, unless changed. */
final class Hotkey {
    static final String KEY = "menu_buttons";
    private static final String STANDARD = KeyEvent.KEYCODE_BUTTON_START + "," + KeyEvent.KEYCODE_BUTTON_SELECT;

    final Set<Integer> held = new TreeSet<>();
    private Set<Integer> wanted;

    Hotkey(GameSettings settings) {
        load(settings);
    }

    void load(GameSettings settings) {
        wanted = parse(settings.get(KEY, STANDARD));
        if (wanted.isEmpty()) {
            wanted = parse(STANDARD);
        }
    }

    private static Set<Integer> parse(String keys) {
        return Arrays.stream(keys.split(",")).filter(key -> key.matches("\\d{1,4}")).map(Integer::valueOf)
                .collect(Collectors.toCollection(TreeSet::new));
    }

    static String text(Set<Integer> keys) {
        return keys.stream().map(String::valueOf).collect(Collectors.joining(","));
    }

    /** Follow a key event. True once, when the last of the buttons goes down. */
    boolean pressed(KeyEvent event) {
        if (!Pad.is(event.getDeviceId())) {
            return false;
        }
        if (event.getAction() == KeyEvent.ACTION_UP) {
            held.remove(event.getKeyCode());
            return false;
        }
        return held.add(event.getKeyCode()) && wanted.contains(event.getKeyCode()) && held.containsAll(wanted);
    }

    @Override
    public String toString() {
        return names(wanted);
    }

    static String names(Set<Integer> keys) {
        // Start comes first, as people say it.
        return keys.stream().map(Hotkey::name).sorted((a, b) -> Boolean.compare(b.equals("Start"), a.equals("Start")))
                .collect(Collectors.joining(" + "));
    }

    private static String name(int key) {
        switch (key) {
            case KeyEvent.KEYCODE_BUTTON_THUMBL:
                return "L3";
            case KeyEvent.KEYCODE_BUTTON_THUMBR:
                return "R3";
            case KeyEvent.KEYCODE_BUTTON_MODE:
                return "Home";
            case KeyEvent.KEYCODE_DPAD_CENTER:
                return "OK";
            default:
                String name = KeyEvent.keyCodeToString(key).replaceFirst("^KEYCODE_(BUTTON_)?", "").replace('_', ' ');
                return name.length() < 3 ? name : name.charAt(0) + name.substring(1).toLowerCase(java.util.Locale.ROOT);
        }
    }
}

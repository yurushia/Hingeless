package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.view.InputDevice;
import android.view.ViewGroup;
import android.widget.TextView;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Predicate;
import java.util.function.Supplier;

/** The game's settings. The launcher and the in-game menu show the same rows. */
final class Options {
    /** The game reads these only when it starts. */
    private static final List<String> AT_START = Arrays.asList("resolution", "aspect", "glow", "frame_rate", "ui_locale", "text_locale");
    private static final String[] LANGUAGES = {"en", "ja", "zh-Hans", "ko", "fr", "de", "es", "it", "pt-BR", "ru"};
    private static final String[] LANGUAGE_NAMES = {"English", "日本語", "简体中文", "한국어", "Français", "Deutsch", "Español", "Italiano",
            "Português (Brasil)", "Русский"};

    private final Activity activity;
    /** Where the game keeps its settings, or null when that storage is missing. */
    private final Supplier<File> folder;
    /** Whose settings, by title ID, or null for the shared ones. */
    private final Supplier<String> title;
    /** Says for which games a change is. */
    private final String reach;
    private final boolean playing;
    private final List<Runnable> summaries = new ArrayList<>();
    /** The page opened last. */
    private Section page;
    /** A change that waits for the game to start again. */
    boolean restart;

    Options(Activity activity, Supplier<File> folder, Supplier<String> title, String reach, boolean playing) {
        this.activity = activity;
        this.folder = folder;
        this.title = title;
        this.reach = reach;
        this.playing = playing;
    }

    /** SMT IV draws an interface of its own, so it has no panels, but more to choose from. */
    private boolean redrawn() {
        return Smt4.TITLE.equals(title.get());
    }

    /** Whether the game's kit has this. The shared settings show what any game may have. */
    private boolean has(Predicate<Library.Kit> what) {
        Library.Kit kit = title.get() != null ? Library.kit(title.get()) : null;
        return title.get() == null || kit != null && what.test(kit);
    }

    /** Every setting, as a few pages. */
    void pages(ViewGroup group) {
        summaries.clear();
        if (!redrawn()) {
            size(group);
        }
        page(group, "Controller", this::controllers, page -> {
            buttons(page, Rows.group(page.groups, "Buttons"));
            if (redrawn()) {
                ViewGroup play = Rows.group(page.groups, "During play");
                toggle(page, play, "Free camera", "free_camera", true,
                        "On. The right stick looks in every direction, B centers", "Off. The right stick only turns left and right");
                toggle(page, play, "Start turns on the battle menu", "battle_menu", true,
                        "On. Every turn starts at Skill", "Off. A turn opens the list you used last");
            }
        });
        page(group, "Display", () -> read().get("resolution", "4") + "x"
                + (redrawn() || has(kit -> kit.wide) ? ", " + read().get("aspect", "16:9") : "")
                + (redrawn() ? read().get("interpolation", true) ? ", smooth motion" : ""
                : has(kit -> kit.smooth) && read().get("frame_rate", "30").equals("60") ? ", 60 FPS" : ""), page -> picture(page, Rows.group(page.groups, "Picture")));
        overlay(group);
        sound(group);
        refresh();
    }

    /** Of the bottom-screen info over the game. */
    void size(ViewGroup group) {
        choice(null, group, "Info panel size", "panel_size", "100", false, new String[] {"80", "90", "100", "115", "130", "150"},
                new String[] {"80%", "90%", "100%", "115%", "130%", "150%, or as large as fits"});
        refresh();
    }

    private void overlay(ViewGroup group) {
        page(group, "Performance overlay",
                () -> read().get("performance_overlay", false) ? "On. " + shownItems() : "Off", this::overlayPage);
        refresh();
    }

    private void sound(ViewGroup group) {
        page(group, redrawn() ? "Sound and language" : "Sound", () -> read().get("mute", false) ? "Muted" : "Volume "
                + read().get("volume", "100") + "%", this::soundPage);
        refresh();
    }

    private void page(ViewGroup group, String title, Supplier<String> summary, Consumer<Section> fill) {
        TextView detail = Rows.row(group, title, () -> {
            page = new Section(activity, title, reach, fill);
            page.show();
        });
        summaries.add(() -> detail.setText(summary.get()));
    }

    /** The rows are the group's own here, without a page between. */
    void buttons(Section page, ViewGroup group) {
        page.row(group, "Controller setup", this::controller,
                detail -> detail.setText(read().get(Pad.KEY, "").isEmpty() ? "Standard buttons" : "Your own buttons"));
        toggle(page, group, "Buttons by position", Pad.BY_POSITION, false,
                "On. A right, B bottom, as on a 3DS", "Off. As printed on the buttons");
        page.row(group, "In-game menu shortcut", () -> {
            if (settings() != null) {
                new HotkeySetup(activity, keys -> set(Hotkey.KEY, "\"" + keys + "\"")).show();
            }
        }, detail -> detail.setText(new Hotkey(read()) + ", or Back"));
    }

    void picture(Section page, ViewGroup group) {
        choice(page, group, "Resolution", "resolution", "4", false, redrawn() ? new String[] {"1", "2", "3", "4"} : new String[] {"1", "2", "3", "4", "5", "6"},
                redrawn() ? new String[] {"1x, the 3DS resolution", "2x", "3x", "4x, sharpest"}
                        : new String[] {"1x, the 3DS resolution", "2x", "3x", "4x", "5x, sharpest on a 1080p screen", "6x, for larger screens"});
        if (redrawn()) {
            toggle(page, group, "Smooth motion", "interpolation", true,
                    "On. Adds a picture between the game's own, up to 60 FPS", "Off. The game's own frame rate");
            choice(page, group, "Screen shape", "aspect", "16:9", true,
                    new String[] {"16:9", "16:10", "21:9", "5:3"}, new String[] {"16:9", "16:10", "21:9", "5:3, as on the 3DS"});
            return;
        }
        if (has(kit -> kit.smooth)) {
            choice(page, group, "Frame rate", "frame_rate", "30", false,
                    new String[] {"30", "60"}, new String[] {"As on the 3DS, battles at 30", "60 FPS in battles too"});
        }
        if (has(kit -> kit.wide)) {
            choice(page, group, "Screen shape", "aspect", "16:9", true,
                    new String[] {"16:9", "5:3"}, new String[] {"16:9, shows more of the map", "5:3, as on the 3DS"});
        }
        // Only of a game that has one, so not among the shared settings.
        if (title.get() != null && has(kit -> kit.glow)) {
            choice(page, group, "Glow", "glow", "false", false,
                    new String[] {"false", "true"}, new String[] {"Off, clean outlines", "On, as on the 3DS. Leaves faint ghosts around characters"});
        }
    }

    void overlayPage(Section page) {
        ViewGroup group = Rows.group(page.groups, "Overlay");
        toggle(page, group, "Show overlay", "performance_overlay", false, "On", "Off");
        page.row(group, "What it shows", this::overlayItems, detail -> detail.setText(shownItems()));
        choice(page, group, "Position", "overlay_position", "bottom-left", true,
                new String[] {"top-left", "top", "top-right", "bottom-left", "bottom", "bottom-right"},
                new String[] {"Top left", "Top center", "Top right", "Bottom left", "Bottom center", "Bottom right"});
        choice(page, group, "Layout", "overlay_layout", "vertical", true,
                new String[] {"vertical", "horizontal"},
                new String[] {"Vertical, one item per line", "Horizontal, in a strip"});
    }

    void soundPage(Section page) {
        ViewGroup group = Rows.group(page.groups, "Sound");
        String[] volumes = new String[11];
        String[] percents = new String[11];
        for (int i = 0; i <= 10; i++) {
            volumes[i] = String.valueOf(100 - 10 * i);
            percents[i] = volumes[i] + "%";
        }
        choice(page, group, "Volume", "volume", "100", false, volumes, percents);
        toggle(page, group, "Mute", "mute", false, "On. The game is silent", "Off");
        if (redrawn()) {
            group = Rows.group(page.groups, "Language");
            choice(page, group, "Game menus", "ui_locale", "en", true, Arrays.copyOf(LANGUAGES, 3), Arrays.copyOf(LANGUAGE_NAMES, 3));
            choice(page, group, "Game text", "text_locale", "en", true, LANGUAGES, LANGUAGE_NAMES);
        }
    }

    void refresh() {
        summaries.forEach(Runnable::run);
        if (page != null) {
            page.refresh();
        }
    }

    /** For showing values. A missing folder reads as the defaults. */
    private GameSettings read() {
        File place = folder.get();
        return new GameSettings(place != null ? place : new File("/missing"), title.get());
    }

    /** For changing values. Never writes to a folder that stands in for a missing card. */
    private GameSettings settings() {
        if (folder.get() != null) {
            return read();
        }
        Rows.message(activity, "Game data is missing", "Insert the SD card it is on, or choose another location under Saves and storage.");
        return null;
    }

    private void set(String key, String value) {
        GameSettings settings = settings();
        if (settings == null) {
            return;
        }
        try {
            settings.set(key, value);
            restart |= AT_START.contains(key);
        } catch (IOException e) {
            Rows.message(activity, "The setting was not saved", e.getMessage());
        }
        refresh();
    }

    private void toggle(Section page, ViewGroup group, String title, String key, boolean standard, String on, String off) {
        page.row(group, title, () -> set(key, String.valueOf(!read().get(key, standard))),
                detail -> detail.setText(read().get(key, standard) ? on : off));
    }

    /** Without a page the detail is written again with the summaries. */
    private void choice(Section page, ViewGroup group, String title, String key, String standard, boolean quoted,
            String[] values, String[] labels) {
        boolean later = playing && AT_START.contains(key);
        Runnable ask = () -> Rows.show(new AlertDialog.Builder(activity).setTitle(title)
                .setSingleChoiceItems(labels, Arrays.asList(values).indexOf(read().get(key, standard)), (dialog, which) -> {
                    dialog.dismiss();
                    if (!values[which].equals(read().get(key, standard))) {
                        set(key, quoted ? "\"" + values[which] + "\"" : values[which]);
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
        Consumer<TextView> describe = detail -> {
            String value = read().get(key, standard);
            int index = Arrays.asList(values).indexOf(value);
            detail.setText((index < 0 ? value : labels[index]) + (later ? "  ·  needs a restart" : ""));
        };
        if (page != null) {
            page.row(group, title, ask, describe);
        } else {
            TextView detail = Rows.row(group, title, ask);
            summaries.add(() -> describe.accept(detail));
        }
    }

    private boolean[] shown() {
        GameSettings settings = read();
        boolean[] shown = new boolean[Overlay.ITEMS.length];
        for (int i = 0; i < shown.length; i++) {
            shown[i] = settings.get(Overlay.ITEMS[i], true);
        }
        return shown;
    }

    private String shownItems() {
        int count = 0;
        for (boolean on : shown()) {
            count += on ? 1 : 0;
        }
        return count == 0 ? "Nothing" : count == Overlay.ITEMS.length ? "Everything" : count + " of " + Overlay.ITEMS.length + " items";
    }

    /** Each press takes effect at once, so there is nothing to confirm. */
    private void overlayItems() {
        Rows.show(new AlertDialog.Builder(activity).setTitle("What the overlay shows")
                .setMultiChoiceItems(Overlay.ITEM_NAMES, shown(), (dialog, which, on) -> set(Overlay.ITEMS[which], String.valueOf(on)))
                .setPositiveButton("Done", null));
    }

    // ---- Controllers ----

    private String controllers() {
        List<String> names = new ArrayList<>();
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice device = InputDevice.getDevice(id);
            // Volume keys and remotes can count as gamepads too, but have no sticks.
            if (Pad.is(id) && device != null && device.getMotionRange(android.view.MotionEvent.AXIS_X) != null) {
                names.add(device.getName());
            }
        }
        return names.isEmpty() ? "No controller found" : String.join(", ", names);
    }

    private void controller() {
        if (settings() == null) {
            return;
        }
        if (read().get(Pad.KEY, "").isEmpty()) {
            setUp();
            return;
        }
        Rows.show(new AlertDialog.Builder(activity).setTitle("Controller setup")
                .setItems(new String[] {"Set up again", "Back to the standard buttons"}, (dialog, which) -> {
                    if (which == 0) {
                        setUp();
                    } else {
                        set(Pad.KEY, "\"\"");
                    }
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void setUp() {
        new PadSetup(activity, setup -> set(Pad.KEY, "\"" + setup + "\"")).show();
    }
}

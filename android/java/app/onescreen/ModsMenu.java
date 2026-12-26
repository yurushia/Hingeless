package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.text.format.Formatter;
import android.view.ViewGroup;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Mods and texture packs, from the launcher and during play. player/src/mods.rs does the work. */
final class ModsMenu extends Page {
    private final File data;
    private final String title;
    private final String name;
    private final boolean running;
    private final GameSettings settings;
    private final Runnable changed;

    ModsMenu(Activity activity, File data, String title, String name, boolean running, Runnable changed) {
        super(activity);
        this.data = data;
        this.title = title;
        this.name = name;
        this.running = running;
        this.changed = changed;
        settings = new GameSettings(data, title);
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        header("Mods and textures", name + (running ? ". Changes show after a restart" : ""),
                "Install from a file", this::pick);
        fill();
    }

    private Object ask(String operation, Object... pairs) throws IOException {
        List<Object> all = new ArrayList<>(Arrays.asList("data", data.getPath(), "title", title));
        all.addAll(Arrays.asList(pairs));
        return Native.ask(operation, all.toArray());
    }

    private void fill() {
        JSONObject view;
        try {
            view = (JSONObject) ask("list");
        } catch (IOException e) {
            row(Rows.group(groups, "Installed"), "Try again", e.getMessage(), () -> rebuild(this::fill));
            return;
        }
        ViewGroup group = Rows.group(groups, "Texture packs");
        List<JSONObject> packs = list(view, "packs");
        if (!packs.isEmpty()) {
            boolean hd = settings.get("hd_textures", true);
            row(group, "HD textures", hd ? "On" : "Off", () -> {
                try {
                    settings.set("hd_textures", String.valueOf(!hd));
                    changed.run();
                } catch (IOException e) {
                    Rows.message(activity, "The setting was not saved", e.getMessage());
                }
                rebuild(this::fill);
            });
        }
        for (JSONObject pack : packs) {
            row(group, pack.optString("name"), (pack.optBoolean("on") ? "On" : "Off")
                    + String.format("  ·  %,d textures  ·  ", pack.optInt("textures"))
                    + Formatter.formatShortFileSize(activity, pack.optLong("bytes")), () -> pack(pack));
        }
        row(group, "Add a texture pack", "ZIP or 7z of PNG textures made for Citra or Azahar", this::pick);
        row(group, "Add an unpacked texture folder", "It is copied. The original stays",
                () -> new Browser(activity, "Texture folder", this::install));

        group = Rows.group(groups, "Mods");
        List<JSONObject> mods = list(view, "mods");
        for (JSONObject mod : mods) {
            row(group, mod.optString("name"), (mod.optBoolean("on") ? "On" : "Off")
                    + (mod.optBoolean("code") ? "  ·  changes the game's code" : ""), () -> mod(mod, mods.size() > 1));
        }
        row(group, "Add a mod", "ZIP or 7z made for Luma3DS, Citra or Azahar", this::pick);
        row(group, "Add an unpacked mod folder", "It is copied. The original stays",
                () -> new Browser(activity, "Mod folder", this::install));
    }

    private static List<JSONObject> list(JSONObject from, String key) {
        List<JSONObject> found = new ArrayList<>();
        JSONArray array = from.optJSONArray(key);
        for (int i = 0; array != null && i < array.length(); i++) {
            found.add(array.optJSONObject(i));
        }
        return found;
    }

    private void pick() {
        new Browser(activity, "Mod or texture pack", this::install, "zip", "7z");
    }

    private void install(String path) {
        work("Install " + new File(path).getName(), Native::cancel, "install", "path", path);
    }

    /** A failure leaves things as they were. */
    private void work(String heading, Runnable cancel, String operation, Object... pairs) {
        Work.run(activity, heading, cancel, status -> {
            Object text = ask(operation, pairs);
            activity.runOnUiThread(changed);
            return text == null ? null : text + (running ? " Restart the game to see it." : "");
        }, () -> rebuild(this::fill));
    }

    private void remove(String name, String operation) {
        Rows.show(new AlertDialog.Builder(activity).setTitle("Remove " + name + "?").setMessage("You can install it again from its file.")
                .setPositiveButton("Remove", (dialog, which) -> work("Remove " + name, null, operation, "name", name))
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
    }

    private void menu(String heading, List<String> labels, List<Runnable> actions) {
        Rows.show(new AlertDialog.Builder(activity).setTitle(heading)
                .setItems(labels.toArray(new String[0]), (dialog, which) -> actions.get(which).run())
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void pack(JSONObject pack) {
        String name = pack.optString("name");
        boolean on = pack.optBoolean("on");
        menu(name, Arrays.asList(on ? "Turn off" : "Turn on, in place of any other", "Remove"), Arrays.asList(
                () -> work(name, null, "turn_pack", "name", name, "on", !on), () -> remove(name, "remove_pack")));
    }

    private void mod(JSONObject mod, boolean ordered) {
        String name = mod.optString("name");
        boolean on = mod.optBoolean("on");
        List<String> labels = new ArrayList<>(Arrays.asList(on ? "Turn off" : "Turn on"));
        List<Runnable> actions = new ArrayList<>(Arrays.asList(() -> work(name, null, "turn_mod", "name", name, "on", !on)));
        if (ordered) {
            labels.addAll(Arrays.asList("Load earlier", "Load later, over the others"));
            actions.add(() -> work(name, null, "move_mod", "name", name, "earlier", true));
            actions.add(() -> work(name, null, "move_mod", "name", name, "earlier", false));
        }
        labels.add("Remove");
        actions.add(() -> remove(name, "remove_mod"));
        menu(name, labels, actions);
    }
}

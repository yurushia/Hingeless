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

/** SMT IV's mods and texture packs, which its own engine installs and manages, from the launcher and during play. */
final class Smt4Mods extends Page {
    interface Changed {
        /** A game that is running has to restart to notice. It must when files it uses are gone. */
        void needsRestart(boolean must);
    }

    private final Smt4 engine;
    private final GameSettings settings;
    private final Changed changed;

    Smt4Mods(Activity activity, Smt4 engine, Changed changed) {
        super(activity);
        this.engine = engine;
        this.changed = changed;
        settings = new GameSettings(new File(engine.option("--data")));
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        header("Mods and textures", engine.running ? "Changes show after a restart" : "",
                "Install from a file", this::pick);
        fill();
    }

    private void fill() {
        JSONObject view;
        try {
            view = (JSONObject) engine.call("list");
        } catch (IOException e) {
            row(Rows.group(groups, "Installed"), "Try again", e.getMessage(), () -> rebuild(this::fill));
            return;
        }
        use(Rows.group(groups, "Use in the game"), view);

        ViewGroup group = Rows.group(groups, "Texture packs");
        for (JSONObject pack : list(view, "packs")) {
            int all = pack.optInt("textures");
            int selected = pack.optInt("selected");
            String size = Formatter.formatShortFileSize(activity, pack.optLong("bytes"));
            String count = selected == all ? String.format("%,d textures", all) : String.format("%,d of %,d textures", selected, all);
            row(group, pack.optString("name"),
                    (pack.optBoolean("on") ? "On" : "Off") + "  ·  " + count + "  ·  " + size, () -> pack(pack));
        }
        row(group, "Add a texture pack from a ZIP", "PNG textures made for Citra or Azahar", this::pick);
        row(group, "Add an unpacked texture folder", "It is copied. The original stays",
                () -> new Browser(activity, "Texture folder", this::install));

        group = Rows.group(groups, "Mods");
        List<JSONObject> packages = list(view, "packages");
        int movable = (int) packages.stream().filter(p -> p.optBoolean("installed")).count();
        for (JSONObject mod : packages) {
            row(group, mod.optString("id") + "  " + mod.optString("version"),
                    mod.optBoolean("on") ? "On" : "Off", () -> mod(mod, movable > 1));
        }
        for (JSONObject addon : list(view, "addons")) {
            String name = addon.optString("label");
            row(group, name, "Installed", () -> remove(name, true, "remove_addon", "id", addon.optString("id")));
        }
        row(group, "Add a mod from a file", "Mod ZIP, translation ZIP, Undub 7z or PlayStation button icons", this::pick);
        JSONArray examples = view.optJSONArray("examples");
        for (int i = 0; i < examples.length(); i++) {
            String id = examples.optString(i);
            boolean payout = id.equals("payout");
            row(group, payout ? "Add Payout" : "Add Training", "Included. "
                            + (payout ? "100 more Macca after each battle" : "250 more experience per enemy, skills cost 2 MP less"),
                    () -> work("Mods", null, "example", "id", id));
        }
    }

    private static List<JSONObject> list(JSONObject from, String key) {
        List<JSONObject> found = new ArrayList<>();
        JSONArray array = from.optJSONArray(key);
        for (int i = 0; i < array.length(); i++) {
            found.add(array.optJSONObject(i));
        }
        return found;
    }

    // ---- What the game uses. Settings::load in src/settings.rs reads these. ----

    private void use(ViewGroup group, JSONObject view) {
        boolean hd = settings.get("hd_textures", false);
        boolean textures = view.optBoolean("textures");
        row(group, "HD textures", !textures ? "Needs a texture pack" : hd ? "On" : "Off", () -> {
            if (textures) {
                set("hd_textures", String.valueOf(!hd));
            } else {
                pick();
            }
        });
        boolean voices = view.optBoolean("voices");
        String undub = "Needs the Undub 7z file";
        choice(group, "Voices", "voice_locale", "en", voices ? null : undub,
                new String[] {"en", "ja"}, new String[] {"English", "Japanese"});
        choice(group, "Movies", "movie_policy", "auto", voices ? null : undub,
                new String[] {"auto", "en", "ja"}, new String[] {"Same as the voices", "English", "Japanese"});
        List<String> icons = new ArrayList<>(Arrays.asList("default"));
        List<String> names = new ArrayList<>(Arrays.asList("Nintendo 3DS"));
        if (view.optBoolean("normal")) {
            icons.add("normal");
            names.add("PlayStation, Circle confirms");
        }
        if (view.optBoolean("flipped")) {
            icons.add("flipped");
            names.add("PlayStation, Cross confirms");
        }
        choice(group, "Button icons", "buttons", "default",
                icons.size() == 1 ? "Needs a button icon ZIP" : null, icons.toArray(new String[0]), names.toArray(new String[0]));
    }

    /** With something missing, the row says what and leads to installing it. */
    private void choice(ViewGroup group, String title, String key, String standard, String missing,
            String[] values, String[] labels) {
        int current = Math.max(0, Arrays.asList(values).indexOf(settings.get(key, standard)));
        row(group, title, missing != null ? missing : labels[current], () -> {
            if (missing != null) {
                pick();
                return;
            }
            Rows.show(new AlertDialog.Builder(activity).setTitle(title)
                    .setSingleChoiceItems(labels, current, (dialog, which) -> {
                        dialog.dismiss();
                        if (which != current) {
                            set(key, "\"" + values[which] + "\"");
                        }
                    })
                    .setNegativeButton(android.R.string.cancel, null));
        });
    }

    private void set(String key, String value) {
        try {
            settings.set(key, value);
            changed.needsRestart(false);
        } catch (IOException e) {
            Rows.message(activity, "The setting was not saved", e.getMessage());
        }
        rebuild(this::fill);
    }

    // ---- Installing and changing ----

    private void pick() {
        new Browser(activity, "Mod or texture pack", this::install, "zip", "7z");
    }

    private void install(String path) {
        work("Install " + new File(path).getName(), Smt4::cancel, "install", "path", path);
    }

    /** The engine checks and applies every change as a whole, so a failure leaves things as they were. */
    private void work(String title, Runnable cancel, String operation, Object... pairs) {
        Work.run(activity, title, cancel, Smt4::progress, status -> {
            Object text = engine.call(operation, pairs);
            activity.runOnUiThread(() -> changed.needsRestart(operation.equals("remove_addon")));
            return text == null ? null : text + (engine.running ? " Restart the game to see it." : "");
        }, () -> rebuild(this::fill));
    }

    private void remove(String name, boolean used, String operation, String key, String value) {
        Rows.show(new AlertDialog.Builder(activity).setTitle("Remove " + name + "?")
                .setMessage("You can install it again from its file." + (used && engine.running
                        ? " The game has to restart right after, and progress since your last save in the game is lost." : ""))
                .setPositiveButton("Remove", (dialog, which) -> work("Remove " + name, null, operation, key, value))
                .setNegativeButton(android.R.string.cancel, null), AlertDialog.BUTTON_NEGATIVE);
    }

    private void menu(String title, List<String> labels, List<Runnable> actions) {
        Rows.show(new AlertDialog.Builder(activity).setTitle(title)
                .setItems(labels.toArray(new String[0]), (dialog, which) -> actions.get(which).run())
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void pack(JSONObject pack) {
        String name = pack.optString("name");
        boolean on = pack.optBoolean("on");
        boolean preload = pack.optBoolean("preload");
        menu(name, Arrays.asList(on ? "Turn off" : "Turn on", "Choose what it replaces",
                preload ? "Stop loading ahead (some textures appear late)" : "Load ahead (no late textures)", "Remove"), Arrays.asList(
                () -> work(name, null, "pack", "name", name, "on", !on),
                () -> categories(pack),
                () -> work(name, null, "preload", "name", name, "on", !preload),
                () -> remove(name, false, "remove_pack", "name", name)));
    }

    private void categories(JSONObject pack) {
        List<JSONObject> categories = list(pack, "categories");
        String[] labels = new String[categories.size()];
        boolean[] on = new boolean[labels.length];
        for (int i = 0; i < labels.length; i++) {
            JSONObject category = categories.get(i);
            labels[i] = category.optString("label") + String.format("  (%,d)", category.optInt("textures"));
            on[i] = category.optBoolean("on");
        }
        String name = pack.optString("name");
        Rows.show(new AlertDialog.Builder(activity).setTitle(name)
                .setMultiChoiceItems(labels, on, (dialog, which, checked) -> on[which] = checked)
                .setPositiveButton("Save", (dialog, which) -> {
                    JSONArray chosen = new JSONArray();
                    for (int i = 0; i < on.length; i++) {
                        if (on[i]) {
                            chosen.put(categories.get(i).optString("id"));
                        }
                    }
                    work(name, null, "categories", "name", name, "on", chosen);
                })
                .setNegativeButton(android.R.string.cancel, null));
    }

    private void mod(JSONObject mod, boolean ordered) {
        String id = mod.optString("id");
        boolean on = mod.optBoolean("on");
        List<String> labels = new ArrayList<>(Arrays.asList(on ? "Turn off" : "Turn on"));
        List<Runnable> actions = new ArrayList<>(Arrays.asList(() -> work(id, null, "package", "id", id, "on", !on)));
        // Packages from a profile.toml the player wrote belong to that file.
        if (mod.optBoolean("installed")) {
            if (ordered) {
                labels.addAll(Arrays.asList("Load earlier", "Load later"));
                actions.add(() -> work(id, null, "move", "id", id, "earlier", true));
                actions.add(() -> work(id, null, "move", "id", id, "earlier", false));
            }
            labels.add("Remove");
            actions.add(() -> remove(id, false, "remove_package", "id", id));
        }
        menu(id, labels, actions);
    }
}

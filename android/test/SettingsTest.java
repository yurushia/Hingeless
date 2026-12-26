package app.onescreen;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/** Runs on the build machine. The engine reads both formats. See src/settings.rs and src/desktop/pads.rs. */
final class SettingsTest {
    public static void main(String[] args) throws IOException {
        File root = java.nio.file.Files.createTempDirectory("onescreen").toFile();
        try {
            settings(new File(root, "new/profile"));
            games(new File(root, "games"));
            mapping();
        } finally {
            Files.delete(root);
        }
        System.out.println("Settings: all tests passed");
    }

    private static void settings(File folder) throws IOException {
        GameSettings settings = new GameSettings(folder);
        equal(settings.get("aspect", "16:9"), "16:9");
        settings.set("aspect", "\"16:10\"");
        settings.set("mute", "true");
        settings.set("mute", "false");
        equal(text(folder), "mute = false\naspect = \"16:10\"\n");

        String written = "# mine\r\nvolume = 55 # quiet\r\nui_locale='ja'\r\n\r\n[controls]\r\nvolume = 7\r\n"
                + "[gamepad]\r\nConfirm = \"b\"\r\n# note\r\nBack = \"a\"\r\n[mods.x]\r\non = true";
        Files.write(new File(folder, "settings.toml"), written);
        equal(settings.get("volume", "100"), "55");
        equal(settings.get("ui_locale", "en"), "ja");
        equal(settings.get("on", "missing"), "missing");
        settings.set("volume", "40");
        settings.set("ui_locale", "\"en\"");
        equal(text(folder), written.replace("= 55", "= 40").replace("'ja'", "\"en\""));
        settings.set("on", "true");
        check(text(folder).startsWith("on = true\n# mine") && text(folder).endsWith("on = true"), text(folder));

        // Only the one table goes.
        settings.clear("gamepad");
        check(!text(folder).contains("Confirm") && !text(folder).contains("Back"), text(folder));
        check(text(folder).endsWith("[controls]\r\nvolume = 7\r\n[mods.x]\r\non = true"), text(folder));
        settings.clear("mods.x");
        check(text(folder).endsWith("volume = 7\r\n"), text(folder));
    }

    private static void games(File folder) throws IOException {
        GameSettings shared = new GameSettings(folder);
        GameSettings one = new GameSettings(folder, "A");
        GameSettings other = new GameSettings(folder, "B");
        shared.set("resolution", "4");
        equal(one.get("resolution", "1"), "4");
        check(!one.own(), "has nothing of its own yet");
        one.set("resolution", "2");
        equal(one.get("resolution", "1") + other.get("resolution", "1") + shared.get("resolution", "1"), "244");
        // The shared one still counts for all it does not say itself.
        shared.set("mute", "true");
        check(one.own() && one.get("mute", false) && !other.own(), "reads what is shared");
        one.reset();
        one.reset();
        equal(one.get("resolution", "1"), "4");
        equal(new GameSettings(folder, null).get("resolution", "1"), "4");
    }

    private static void mapping() {
        equal(Pad.mapping("", false).get("k96"), "1");
        equal(Pad.mapping("", true).get("k96"), "2");
        equal(Pad.mapping("", false).get("-a16"), "64");
        // A and B are the other way round, and L is on a trigger that showed the bottom screen.
        java.util.Map<String, Integer> own = Pad.mapping("1:k97,2:k96,512:+a17,x:k1,4:zz", false);
        equal(own.get("k97"), "1");
        equal(own.get("k96"), "2");
        equal(own.get("+a17"), "512");
        equal(own.get("k104"), "4096");
        equal(own.get("k102"), "null");
        equal(own.get("k108"), "8");
    }

    private static String text(File folder) throws IOException {
        return new String(java.nio.file.Files.readAllBytes(new File(folder, "settings.toml").toPath()), StandardCharsets.UTF_8);
    }

    private static void equal(Object actual, String expected) {
        check(String.valueOf(actual).equals(expected), "expected " + expected + " but got " + actual);
    }

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new AssertionError(message);
        }
    }
}

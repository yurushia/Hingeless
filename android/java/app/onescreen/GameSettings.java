package app.onescreen;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The game's settings.toml, which its pause menu also edits. Only the plain
 * values above the first table are touched, so everything else stays as it is.
 * A game has a file of its own with only what differs from the shared one.
 */
final class GameSettings {
    private final File file;
    /** What holds where this one says nothing, or null. */
    private final GameSettings shared;

    /** The settings every game shares. */
    GameSettings(File folder) {
        file = new File(folder, "settings.toml");
        shared = null;
    }

    /** One game's, by its title ID. Null stands for the shared ones. */
    GameSettings(File folder, String title) {
        file = new File(folder, title != null ? "settings-" + title + ".toml" : "settings.toml");
        shared = title != null ? new GameSettings(folder) : null;
    }

    /** Whether this game differs from the others. */
    boolean own() {
        return shared != null && file.isFile();
    }

    /** Back to what every game shares. */
    void reset() throws IOException {
        if (own()) {
            Files.delete(file);
        }
    }

    private String read() throws IOException {
        return file.isFile() ? new String(java.nio.file.Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8) : "";
    }

    /** Where the first table begins. A key below it means something else. */
    private static int top(String text) {
        Matcher table = Pattern.compile("(?m)^[ \\t]*\\[").matcher(text);
        return table.find() ? table.start() : text.length();
    }

    private static Matcher find(String text, String key) {
        return Pattern.compile("(?m)^([ \\t]*" + key + "[ \\t]*=[ \\t]*)(\"[^\"\\r\\n]*\"|'[^'\\r\\n]*'|[^\\s#]+)")
                .matcher(text).region(0, top(text));
    }

    String get(String key, String fallback) {
        try {
            Matcher line = find(read(), key);
            if (line.find()) {
                return line.group(2).replaceAll("^[\"']|[\"']$", "");
            }
        } catch (IOException ignored) {
            // As if it said nothing.
        }
        return shared != null ? shared.get(key, fallback) : fallback;
    }

    boolean get(String key, boolean fallback) {
        return Boolean.parseBoolean(get(key, String.valueOf(fallback)));
    }

    /** The value as TOML spells it: true, 2 or "16:9". */
    void set(String key, String value) throws IOException {
        String text = read();
        Matcher line = find(text, key);
        text = line.find() ? text.substring(0, line.start(2)) + value + text.substring(line.end(2))
                : key + " = " + value + "\n" + text;
        Files.write(file, text);
    }

    /** Remove a table and everything in it. */
    void clear(String table) throws IOException {
        String text = read();
        String kept = text.replaceAll("(?m)^[ \\t]*\\[" + table + "\\][^\\n]*\\n?(?:(?![ \\t]*\\[)[^\\n]*\\n?)*?(?=^[ \\t]*\\[|\\z)", "");
        if (!kept.equals(text)) {
            Files.write(file, kept);
        }
    }
}

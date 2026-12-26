package app.onescreen;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.function.BooleanSupplier;
import java.util.function.LongConsumer;

/** The newest Hingeless on GitHub. Its tag is the version, such as v0.7.0, and Hingeless.apk is attached to it. */
final class Release {
    static final String PROJECT = "yurushia/Hingeless";
    static final String APK = "Hingeless.apk";
    private static final String PLACE = "GitHub";
    private static final String DOWNLOADS = "https://github.com/" + PROJECT + "/releases/download/";
    private static final String HASH = "sha256:";

    final String version;
    final String notes;
    final long size;
    private final String address;
    private final String hash;

    Release(String version, String notes, long size, String address, String hash) {
        this.version = version;
        this.notes = notes;
        this.size = size;
        this.address = address;
        this.hash = hash;
    }

    /** Slow. Null when there is none yet. */
    static Release newest() throws IOException {
        try {
            return read(Web.get("https://api.github.com/repos/" + PROJECT + "/releases/latest", PLACE,
                    (in, length) -> new String(Web.bytes(in, 1 << 20), StandardCharsets.UTF_8)));
        } catch (FileNotFoundException e) {
            return null;
        }
    }

    static Release read(String answer) throws IOException {
        try {
            JSONObject release = new JSONObject(answer);
            String version = release.getString("tag_name").replaceFirst("^v", "");
            JSONArray files = release.getJSONArray("assets");
            for (int i = 0; i < files.length(); i++) {
                JSONObject file = files.getJSONObject(i);
                String address = file.getString("browser_download_url"), hash = file.optString("digest");
                if (file.getString("name").equals(APK) && trusted(address, hash)) {
                    String notes = release.isNull("body") ? "" : release.optString("body").replace("\r", "").trim();
                    return new Release(version, notes, file.getLong("size"), address, hash.substring(HASH.length()));
                }
            }
        } catch (JSONException e) {
            throw new IOException(PLACE + "'s answer could not be read.");
        }
        throw new IOException("The newest version has no app to download yet. Try again later.");
    }

    /** Only files of this project, and only with a hash to check them by. */
    static boolean trusted(String address, String hash) {
        return address.startsWith(DOWNLOADS) && hash.matches(HASH + "[0-9a-f]{64}");
    }

    /** Whether one version comes after another. What follows a dash is only a rebuild of the same one. */
    static boolean newer(String version, String than) {
        int[] one = numbers(version), other = numbers(than);
        for (int i = 0; i < one.length; i++) {
            if (one[i] != other[i]) {
                return one[i] > other[i];
            }
        }
        return false;
    }

    private static int[] numbers(String version) {
        int[] numbers = new int[3];
        String[] parts = version.split("-")[0].split("\\.");
        for (int i = 0; i < Math.min(parts.length, numbers.length); i++) {
            numbers[i] = parts[i].matches("[0-9]{1,6}") ? Integer.parseInt(parts[i]) : 0;
        }
        return numbers;
    }

    /** Slow. Only a complete download that is what GitHub says it is gets this name. */
    void fetch(File to, LongConsumer progress, BooleanSupplier stopped) throws IOException {
        if (to.isFile() && to.length() == size && hash(to).equals(hash)) {
            return;
        }
        File part = new File(to.getPath() + ".part");
        try {
            Web.get(address, PLACE, (in, length) -> {
                try (OutputStream out = new FileOutputStream(part)) {
                    byte[] some = new byte[1 << 16];
                    long done = 0;
                    for (int count; (count = in.read(some)) > 0; ) {
                        if (stopped.getAsBoolean()) {
                            throw new Stopped();
                        }
                        out.write(some, 0, count);
                        progress.accept(done += count);
                        if (done > size) {
                            break;
                        }
                    }
                }
                return null;
            });
            check(part);
            if (!part.renameTo(to)) {
                throw new IOException("The update could not be kept.");
            }
        } finally {
            part.delete();
        }
    }

    void check(File file) throws IOException {
        if (file.length() != size || !hash(file).equals(hash)) {
            throw new IOException("The download was damaged. Try again.");
        }
    }

    static String hash(File file) throws IOException {
        try (InputStream in = new FileInputStream(file)) {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            byte[] part = new byte[1 << 16];
            for (int count; (count = in.read(part)) > 0; ) {
                digest.update(part, 0, count);
            }
            StringBuilder text = new StringBuilder();
            for (byte value : digest.digest()) {
                text.append(String.format("%02x", value));
            }
            return text.toString();
        } catch (NoSuchAlgorithmException e) {
            throw new IOException(e);
        }
    }

    /** The player cancelled. */
    static final class Stopped extends IOException {
    }
}

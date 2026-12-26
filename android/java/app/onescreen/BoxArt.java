package app.onescreen;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/** Box covers from libretro's open collection. It needs no account, and only the picked cover's name is sent. */
final class BoxArt {
    private static final String COLLECTION = "libretro-thumbnails/Nintendo_-_Nintendo_3DS";
    private static final String FOLDER = "Named_Boxarts";
    /** From this on, two names are taken for the same game without asking. */
    static final double SURE = 0.6;
    /** Smaller files are links to other names, not pictures. */
    private static final int PICTURE = 1000;
    private static final long KEEP = 30L * 24 * 60 * 60 * 1000;
    private static final int TIMEOUT = 15000;
    private static final int LARGEST = 16 << 20;

    private BoxArt() {
    }

    /** Slow. Every cover there is. The list is kept for a month. */
    static List<String> names(File cache) throws IOException {
        File kept = new File(cache, "covers.json");
        boolean fresh = kept.isFile() && System.currentTimeMillis() - kept.lastModified() < KEEP;
        byte[] list = fresh ? java.nio.file.Files.readAllBytes(kept.toPath())
                : get("https://api.github.com/repos/" + COLLECTION + "/git/trees/master:" + FOLDER);
        List<String> names = new ArrayList<>();
        try {
            JSONArray files = new JSONObject(new String(list, StandardCharsets.UTF_8)).getJSONArray("tree");
            for (int i = 0; i < files.length(); i++) {
                String name = files.getJSONObject(i).getString("path");
                if (name.endsWith(".png") && files.getJSONObject(i).optInt("size") >= PICTURE) {
                    names.add(name.substring(0, name.length() - 4));
                }
            }
        } catch (JSONException e) {
            throw new IOException("The list of covers could not be read.");
        }
        if (!fresh) {
            java.nio.file.Files.write(kept.toPath(), list);
        }
        return names;
    }

    /** Slow. */
    static void fetch(String name, File to) throws IOException {
        java.nio.file.Files.write(to.toPath(), get("https://raw.githubusercontent.com/" + COLLECTION + "/master/" + FOLDER + "/" + encode(name + ".png")));
    }

    static String encode(String name) throws IOException {
        return URLEncoder.encode(name, "UTF-8").replace("+", "%20");
    }

    private static byte[] get(String address) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
        connection.setConnectTimeout(TIMEOUT);
        connection.setReadTimeout(TIMEOUT);
        // Android's own would tell which device this is.
        connection.setRequestProperty("User-Agent", "Mozilla/5.0");
        try {
            int answer = connection.getResponseCode();
            if (answer != 200) {
                throw new IOException(answer == 403 || answer == 429 ? "The cover collection is busy. Try again in an hour." : "The cover collection answered with error " + answer + ".");
            }
            ByteArrayOutputStream all = new ByteArrayOutputStream();
            try (InputStream in = connection.getInputStream()) {
                byte[] part = new byte[1 << 16];
                for (int count; (count = in.read(part)) > 0; ) {
                    all.write(part, 0, count);
                    if (all.size() > LARGEST) {
                        throw new IOException("The cover is too large.");
                    }
                }
            }
            return all.toByteArray();
        } catch (java.net.UnknownHostException | java.net.ConnectException | java.net.SocketTimeoutException e) {
            throw new IOException("The cover collection cannot be reached. Is this device online?");
        } finally {
            connection.disconnect();
        }
    }

    // ---- Which cover belongs to which game ----

    /** The names closest to any of the wanted ones first. Names with nothing in common are left out. */
    static List<String> rank(List<String> names, String... wanted) {
        Map<String, Double> scores = new HashMap<>();
        for (String name : names) {
            double best = alike(name, wanted);
            if (best > 0) {
                scores.put(name, best);
            }
        }
        List<String> ranked = new ArrayList<>(scores.keySet());
        // Kits are made for USA versions, so of the same game in several countries that one is first.
        ranked.sort(Comparator.comparingDouble((String name) -> -scores.get(name)).thenComparing(name -> !name.contains("(USA)")).thenComparing(name -> name));
        return ranked;
    }

    /** From 0 to 1, by the words they share. */
    static double alike(String name, String... wanted) {
        Set<String> words = words(name);
        double best = 0;
        for (String other : wanted) {
            Set<String> others = words(other);
            Set<String> both = new HashSet<>(words);
            both.retainAll(others);
            best = Math.max(best, 2.0 * both.size() / Math.max(1, words.size() + others.size()));
        }
        return best;
    }

    private static Set<String> words(String name) {
        Set<String> words = new HashSet<>();
        for (String word : name.toLowerCase(Locale.ROOT).split("[^\\p{L}\\p{N}]+")) {
            if (!word.isEmpty()) {
                words.add(word);
            }
        }
        return words;
    }
}

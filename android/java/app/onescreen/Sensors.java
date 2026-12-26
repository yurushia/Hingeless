package app.onescreen;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Processor and GPU use and temperature from the kernel's own files. Each
 * device decides which ones an app may read. NaN stands for one it may not.
 */
final class Sensors {
    private static final String KGSL = "sys/class/kgsl/kgsl-3d0/";
    private static final Pattern NUMBER = Pattern.compile("-?\\d+");

    private final File root;
    private final List<File> cpuZones = new ArrayList<>();
    private final List<File> gpuZones = new ArrayList<>();
    /** False when only this game's own share of the processor is known. */
    boolean wholeCpu;
    private long busyBefore = -1;
    private long totalBefore;

    Sensors(File root) {
        this.root = root;
        File[] zones = new File(root, "sys/class/thermal").listFiles((folder, name) -> name.startsWith("thermal_zone"));
        for (File zone : zones != null ? zones : new File[0]) {
            String type = read(new File(zone, "type")).toLowerCase(Locale.ROOT);
            if (type.contains("gpu")) {
                gpuZones.add(new File(zone, "temp"));
            } else if (type.contains("cpu")) {
                cpuZones.add(new File(zone, "temp"));
            }
        }
    }

    /** Percent of all cores since the last call. `now` is in nanoseconds. */
    float cpu(long now, int cores) {
        long busy;
        long total;
        long[] all = numbers(firstLine("proc/stat").replaceFirst("^cpu ", ""));
        boolean whole = all.length >= 5;
        if (whole) {
            // user nice system idle iowait irq softirq steal. Guest time is already in user.
            total = 0;
            for (int i = 0; i < Math.min(all.length, 8); i++) {
                total += all[i];
            }
            busy = total - all[3] - all[4];
        } else {
            String self = firstLine("proc/self/stat");
            // The name before the last bracket can hold anything.
            long[] own = numbers(self.substring(self.lastIndexOf(')') + 1));
            if (own.length < 12) {
                return Float.NaN;
            }
            // The kernel counts both in hundredths of a second.
            busy = own[10] + own[11];
            total = now / 10_000_000 * cores;
        }
        boolean first = busyBefore < 0 || whole != wholeCpu;
        long worked = busy - busyBefore;
        long passed = total - totalBefore;
        wholeCpu = whole;
        busyBefore = busy;
        totalBefore = total;
        return first || passed <= 0 ? Float.NaN : Math.max(0, Math.min(100, 100f * worked / passed));
    }

    float cpuTemperature() {
        return hottest(cpuZones);
    }

    float gpu() {
        for (String name : new String[] {KGSL + "gpu_busy_percentage", "sys/kernel/gpu/gpu_busy"}) {
            long[] percent = numbers(firstLine(name));
            if (percent.length != 0) {
                return Math.max(0, Math.min(100, percent[0]));
            }
        }
        long[] busy = numbers(firstLine(KGSL + "gpubusy"));
        if (busy.length < 2) {
            return Float.NaN;
        }
        return busy[1] <= 0 ? 0 : Math.min(100, 100f * busy[0] / busy[1]);
    }

    float gpuTemperature() {
        float own = degrees(new File(root, KGSL + "temp"));
        return Float.isNaN(own) ? hottest(gpuZones) : own;
    }

    /** What the battery gives in watts, negative while it charges. */
    static float watts(long current, int voltage, boolean charging) {
        if (current == 0 || current == Long.MIN_VALUE || current == Integer.MIN_VALUE || voltage <= 0) {
            return Float.NaN;
        }
        // Documented as microamperes. Some devices count milliamperes, and the sign differs too.
        double amperes = Math.abs(current) / (Math.abs(current) < 15_000 ? 1e3 : 1e6);
        double volts = voltage / (voltage < 100 ? 1. : 1e3);
        return (float) (charging ? -amperes * volts : amperes * volts);
    }

    private static float hottest(List<File> zones) {
        float hottest = Float.NaN;
        for (File zone : zones) {
            float degrees = degrees(zone);
            if (!(degrees <= hottest)) {
                hottest = Float.isNaN(degrees) ? hottest : degrees;
            }
        }
        return hottest;
    }

    private static float degrees(File file) {
        long[] value = numbers(read(file));
        float degrees = value.length == 0 ? Float.NaN : value[0] < 1000 ? value[0] : value[0] / 1000f;
        // An idle sensor reports zero or a large negative number.
        return degrees > 0 && degrees < 150 ? degrees : Float.NaN;
    }

    /** The first twelve. Later ones in a process's line can be too big for a long. */
    private static long[] numbers(String text) {
        List<Long> found = new ArrayList<>();
        Matcher number = NUMBER.matcher(text);
        while (found.size() < 12 && number.find()) {
            found.add(Long.parseLong(number.group()));
        }
        return found.stream().mapToLong(Long::longValue).toArray();
    }

    private String firstLine(String name) {
        return read(new File(root, name)).split("\n", 2)[0];
    }

    /** Kernel files say they are empty, so read until the end. */
    private static String read(File file) {
        try (java.io.InputStream in = new java.io.FileInputStream(file)) {
            byte[] start = new byte[4096];
            int length = in.read(start);
            return length <= 0 ? "" : new String(start, 0, length, StandardCharsets.US_ASCII).trim();
        } catch (IOException e) {
            return "";
        }
    }
}

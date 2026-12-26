package app.onescreen;

import java.io.File;
import java.io.IOException;

/** Runs on the build machine with made-up kernel files. */
final class SensorsTest {
    private static final String KGSL = "sys/class/kgsl/kgsl-3d0/";

    public static void main(String[] args) throws IOException {
        File root = java.nio.file.Files.createTempDirectory("hingeless").toFile();
        try {
            nothing(new File(root, "denied"));
            snapdragon(new File(root, "thor"));
            ownShare(new File(root, "own"));
            power();
        } finally {
            Files.delete(root);
        }
        System.out.println("Sensors: all tests passed");
    }

    private static void nothing(File root) {
        Sensors sensors = new Sensors(root);
        equal(sensors.cpu(0, 8), Float.NaN);
        equal(sensors.cpu(1_000_000_000, 8), Float.NaN);
        equal(sensors.cpuTemperature(), Float.NaN);
        equal(sensors.gpu(), Float.NaN);
        equal(sensors.gpuTemperature(), Float.NaN);
    }

    private static void snapdragon(File root) throws IOException {
        zone(root, 0, "cpu-1-0-0", "61200");
        zone(root, 1, "cpu-0-0-0", "58000");
        zone(root, 2, "gpuss-0", "57000");
        zone(root, 3, "gpuss-1", "57500");
        zone(root, 4, "battery", "99000");
        zone(root, 5, "cpuss-2", "-273000");
        write(root, "proc/stat", "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 1 2 3 4 5\n");
        Sensors sensors = new Sensors(root);
        equal(sensors.cpu(0, 8), Float.NaN);
        write(root, "proc/stat", "cpu  120 0 110 860 10 0 0 0 50 0\ncpu0 1 2 3 4 5\n");
        equal(sensors.cpu(0, 8), 30);
        check(sensors.wholeCpu, "whole processor");
        equal(sensors.cpuTemperature(), 61.2f);
        equal(sensors.gpuTemperature(), 57.5f);
        write(root, KGSL + "temp", "59000");
        equal(sensors.gpuTemperature(), 59);

        write(root, KGSL + "gpubusy", " 250000 1000000");
        equal(sensors.gpu(), 25);
        write(root, KGSL + "gpubusy", "      0       0");
        equal(sensors.gpu(), 0);
        write(root, KGSL + "gpu_busy_percentage", "43 %");
        equal(sensors.gpu(), 43);
    }

    private static void ownShare(File root) throws IOException {
        String before = "7 (a (b) 9) S 1 7 7 0 -1 1 0 0 0 0 ";
        write(root, "proc/self/stat", before + "300 100 0 0 10 -10 40 0 9559 16596959232 86504 18446744073709551615");
        Sensors sensors = new Sensors(root);
        equal(sensors.cpu(5_000_000_000L, 8), Float.NaN);
        // 160 hundredths of a second on 8 cores during one second.
        write(root, "proc/self/stat", before + "420 140 0 0 10 -10 40");
        equal(sensors.cpu(6_000_000_000L, 8), 20);
        check(!sensors.wholeCpu, "own share");
    }

    private static void power() {
        equal(Sensors.watts(-1_500_000, 4000, false), 6);
        equal(Sensors.watts(1_500_000, 4000, false), 6);
        equal(Sensors.watts(1500, 4, false), 6);
        equal(Sensors.watts(3_000_000, 4000, true), -12);
        equal(Sensors.watts(Long.MIN_VALUE, 4000, false), Float.NaN);
        equal(Sensors.watts(Integer.MIN_VALUE, 4000, false), Float.NaN);
        equal(Sensors.watts(-1_500_000, 0, false), Float.NaN);
    }

    private static void zone(File root, int number, String type, String value) throws IOException {
        write(root, "sys/class/thermal/thermal_zone" + number + "/type", type + "\n");
        write(root, "sys/class/thermal/thermal_zone" + number + "/temp", value + "\n");
    }

    private static void write(File root, String name, String text) throws IOException {
        File file = new File(root, name);
        file.getParentFile().mkdirs();
        java.nio.file.Files.write(file.toPath(), text.getBytes());
    }

    private static void equal(float actual, float expected) {
        check(Float.isNaN(expected) ? Float.isNaN(actual) : Math.abs(actual - expected) < 0.01, "expected " + expected + " but got " + actual);
    }

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new AssertionError(message);
        }
    }
}

package app.onescreen;

import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.os.BatteryManager;
import android.util.Log;
import android.view.View;

import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/** The performance overlay, over the game. */
final class Overlay extends View {
    /** Everything it can show, by the names of the settings. */
    static final String[] ITEMS = {"overlay_fps", "overlay_speed", "overlay_frame_time", "overlay_graph",
            "overlay_cpu", "overlay_gpu", "overlay_temperature", "overlay_battery", "overlay_power", "overlay_driver"};
    static final String[] ITEM_NAMES = {"FPS", "Game speed", "Frame time", "Frame time graph", "CPU use",
            "GPU use", "Temperatures", "Battery", "Power use", "GPU driver"};

    /** NaN means the device does not tell. */
    private static final class Reading {
        float cpu = Float.NaN;
        boolean wholeCpu;
        float cpuTemperature = Float.NaN;
        float gpu = Float.NaN;
        float gpuTemperature = Float.NaN;
        float battery = Float.NaN;
        float watts = Float.NaN;
    }

    private static final float TEXT = 13;
    /** Text smaller than this share of its size is hard to read. A strip that needs it takes two lines. */
    private static final float SMALLEST = 0.8f;
    /** Names of drivers can be whole sentences. */
    private static final int NAME = 26;

    private final Paint text = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG | Paint.LINEAR_TEXT_FLAG);
    private final Paint back = new Paint();
    private final Paint bar = new Paint();
    private final float dp = getResources().getDisplayMetrics().density;
    private final String driver;
    private final float[] now = new float[3];
    private final float[] frames = new float[120];
    private int frameCount;
    private final boolean[] on = new boolean[ITEMS.length];
    private String position = "bottom-left";
    private boolean horizontal;
    private volatile Reading reading = new Reading();
    private ScheduledExecutorService timer;

    Overlay(Context context, String driver) {
        super(context);
        this.driver = driver != null && driver.length() > NAME ? driver.substring(0, NAME - 1).trim() + "…" : driver;
        text.setTypeface(Typeface.MONOSPACE);
        text.setColor(0xFFF1F3F7);
        back.setColor(0xA00D1016);
        setVisibility(GONE);
    }

    void load(GameSettings settings) {
        setVisibility(settings.get("performance_overlay", false) ? VISIBLE : GONE);
        for (int i = 0; i < ITEMS.length; i++) {
            on[i] = settings.get(ITEMS[i], true);
        }
        position = settings.get("overlay_position", "bottom-left");
        horizontal = settings.get("overlay_layout", "vertical").equals("horizontal");
        invalidate();
    }

    /** Read the device while the overlay shows, off the threads that matter. A kernel file can take a while to answer. */
    void run(boolean playing) {
        boolean wanted = playing && getVisibility() == VISIBLE;
        if (wanted == (timer != null)) {
            return;
        }
        if (!wanted) {
            timer.shutdownNow();
            timer = null;
            return;
        }
        timer = Executors.newSingleThreadScheduledExecutor();
        Sensors[] sensors = new Sensors[1];
        timer.scheduleWithFixedDelay(() -> {
            try {
                if (sensors[0] == null) {
                    sensors[0] = new Sensors(new File("/"));
                }
                reading = read(sensors[0]);
            } catch (RuntimeException e) {
                // Thrown on, it would silently end every later reading.
                Log.w("Hingeless", "Cannot read the sensors", e);
            }
        }, 0, 1, TimeUnit.SECONDS);
    }

    private Reading read(Sensors sensors) {
        Reading reading = new Reading();
        // The last announcement. No receiver stays registered.
        Intent battery = getContext().registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (battery != null) {
            int scale = battery.getIntExtra(BatteryManager.EXTRA_SCALE, 0);
            int charge = battery.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
            reading.battery = scale > 0 && charge >= 0 ? 100f * charge / scale : Float.NaN;
            boolean charging = battery.getIntExtra(BatteryManager.EXTRA_STATUS, 0) == BatteryManager.BATTERY_STATUS_CHARGING;
            if (charging || battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) == 0) {
                // On the charger with a full battery, the battery says nothing about the device's use.
                long current = getContext().getSystemService(BatteryManager.class).getLongProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW);
                reading.watts = Sensors.watts(current, battery.getIntExtra(BatteryManager.EXTRA_VOLTAGE, 0), charging);
            }
        }
        reading.cpu = sensors.cpu(System.nanoTime(), Runtime.getRuntime().availableProcessors());
        reading.wholeCpu = sensors.wholeCpu;
        reading.cpuTemperature = sensors.cpuTemperature();
        reading.gpu = sensors.gpu();
        reading.gpuTemperature = sensors.gpuTemperature();
        return reading;
    }

    void refresh() {
        if (getVisibility() == VISIBLE) {
            frameCount = Native.stats(now, frames);
            invalidate();
        }
    }

    private static String number(String format, float value) {
        return Float.isNaN(value) ? "n/a" : String.format(Locale.ROOT, format, value);
    }

    private List<String> lines() {
        Reading r = reading;
        // In a strip each number keeps its room, or everything after it would move all the time.
        String[] all = {
            number(horizontal ? "%3.0f FPS" : "%.0f FPS", now[0]),
            "Speed " + number(horizontal ? "%3.0f%%" : "%.0f%%", now[1]),
            "Frame " + number(horizontal ? "%5.1f ms" : "%.1f ms", now[2]),
            null,
            (r.wholeCpu || Float.isNaN(r.cpu) ? "CPU " : "CPU (game) ") + number(horizontal ? "%3.0f%%" : "%.0f%%", r.cpu),
            "GPU " + number(horizontal ? "%3.0f%%" : "%.0f%%", r.gpu),
            "CPU " + number("%.0f°C", r.cpuTemperature) + "  GPU " + number("%.0f°C", r.gpuTemperature),
            "Battery " + number("%.0f%%", r.battery),
            r.watts < 0 ? "Charging " + number(horizontal ? "%4.1f W" : "%.1f W", -r.watts) : "Power " + number(horizontal ? "%4.1f W" : "%.1f W", r.watts),
            driver,
        };
        List<String> lines = new ArrayList<>();
        for (int i = 0; i < all.length; i++) {
            if (on[i] && all[i] != null) {
                lines.add(all[i]);
            }
        }
        return lines;
    }

    private float width(List<String> strip, float gap) {
        float width = -gap;
        for (String part : strip) {
            width += text.measureText(part) + gap;
        }
        return Math.max(0, width);
    }

    /** One line, or two of about the same width when one would get too small. The graph ends the last one. */
    private List<List<String>> strips(List<String> parts, float graph, float gap, float room) {
        List<List<String>> best = new ArrayList<>();
        best.add(parts);
        float narrowest = width(parts, gap) + graph;
        if (narrowest * SMALLEST > room) {
            for (int i = 1; i < parts.size(); i++) {
                List<String> first = parts.subList(0, i);
                List<String> second = parts.subList(i, parts.size());
                float widest = Math.max(width(first, gap), width(second, gap) + graph);
                if (widest < narrowest) {
                    narrowest = widest;
                    best = Arrays.asList(first, second);
                }
            }
        }
        return best;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        List<String> parts = lines();
        boolean graph = on[3];
        if (parts.isEmpty() && !graph) {
            return;
        }
        float pad = 6 * dp;
        float gap = 14 * dp;
        float graphWidth = 120 * dp;
        float graphHeight = 28 * dp;
        float room = getWidth() - 4 * pad;
        text.setTextSize(TEXT * dp);
        List<List<String>> rows = new ArrayList<>();
        if (horizontal) {
            rows = strips(parts, graph ? graphWidth + gap : 0, gap, room);
        } else {
            for (String part : parts) {
                rows.add(Collections.singletonList(part));
            }
        }
        // In a column the graph has a row of its own, in a strip it is the last thing in the last line.
        float width = graph && !horizontal ? graphWidth : 0;
        for (int i = 0; i < rows.size(); i++) {
            width = Math.max(width, width(rows.get(i), gap) + (graph && horizontal && i == rows.size() - 1 ? graphWidth + gap : 0));
        }
        float scale = Math.min(1, room / width);
        text.setTextSize(TEXT * dp * scale);
        width *= scale;
        gap *= scale;
        graphWidth *= scale;
        graphHeight *= scale;
        float line = text.getFontSpacing();
        float last = graph && horizontal ? Math.max(line, graphHeight) : line;
        float height = rows.isEmpty() ? 0 : (rows.size() - 1) * line + last;
        height += graph && !horizontal ? graphHeight + pad : 0;

        float boxWidth = width + 2 * pad;
        float boxHeight = height + 2 * pad;
        float left = position.endsWith("left") ? pad : position.endsWith("right") ? getWidth() - boxWidth - pad : (getWidth() - boxWidth) / 2;
        float top = position.startsWith("top") ? pad : getHeight() - boxHeight - pad;
        canvas.drawRoundRect(left, top, left + boxWidth, top + boxHeight, pad, pad, back);
        float x = left + pad;
        float y = top + pad;
        float base = -text.getFontMetrics().ascent;
        for (int i = 0; i < rows.size(); i++) {
            float tall = i == rows.size() - 1 ? last : line;
            x = left + pad;
            for (String part : rows.get(i)) {
                canvas.drawText(part, x, y + base + (tall - line) / 2, text);
                x += text.measureText(part) + gap;
            }
            y += tall;
        }
        if (graph) {
            x = horizontal ? x : left + pad;
            y = top + boxHeight - pad - graphHeight;
            // Two of the display's 60 Hz steps fill it. A bar over one and a half was a late picture.
            float step = graphWidth / frames.length;
            for (int i = 0; i < frameCount; i++) {
                bar.setColor(frames[i] > 25 ? 0xFFF2B872 : 0xFF8FAEF2);
                float tall = Math.min(1, frames[i] / 33.4f) * graphHeight;
                canvas.drawRect(x + i * step, y + graphHeight - tall, x + (i + 1) * step, y + graphHeight, bar);
            }
        }
    }
}

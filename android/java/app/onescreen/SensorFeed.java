package app.onescreen;

import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.BatteryManager;
import android.util.Log;

import java.io.File;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/** Sends the device's readings to the performance overlay once a second. */
final class SensorFeed {
    private final Context context;
    private ScheduledExecutorService timer;

    SensorFeed(Context context) {
        this.context = context.getApplicationContext();
    }

    /** Off the game's own threads. A kernel file can take a while to answer. */
    void run(boolean on) {
        if (on == (timer != null)) {
            return;
        }
        if (!on) {
            timer.shutdownNow();
            timer = null;
            return;
        }
        timer = Executors.newSingleThreadScheduledExecutor();
        Sensors[] sensors = new Sensors[1];
        timer.scheduleWithFixedDelay(() -> {
            if (sensors[0] == null) {
                sensors[0] = new Sensors(new File("/"));
            }
            try {
                send(sensors[0]);
            } catch (RuntimeException e) {
                // Thrown on, it would silently end every later reading.
                Log.w("Hingeless", "Cannot read the sensors", e);
            }
        }, 0, 1, TimeUnit.SECONDS);
    }

    private void send(Sensors sensors) {
        // The last announcement. No receiver stays registered.
        Intent battery = context.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        float level = Float.NaN;
        float temperature = Float.NaN;
        float watts = Float.NaN;
        if (battery != null) {
            int scale = battery.getIntExtra(BatteryManager.EXTRA_SCALE, 0);
            int charge = battery.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
            level = scale > 0 && charge >= 0 ? 100f * charge / scale : level;
            int tenths = battery.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, 0);
            temperature = tenths > 0 ? tenths / 10f : temperature;
            boolean charging = battery.getIntExtra(BatteryManager.EXTRA_STATUS, 0) == BatteryManager.BATTERY_STATUS_CHARGING;
            boolean plugged = battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0;
            if (charging || !plugged) {
                // On the charger with a full battery, the battery says nothing about the device's use.
                long current = context.getSystemService(BatteryManager.class).getLongProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW);
                watts = Sensors.watts(current, battery.getIntExtra(BatteryManager.EXTRA_VOLTAGE, 0), charging);
            }
        }
        float cpu = sensors.cpu(System.nanoTime(), Runtime.getRuntime().availableProcessors());
        publish(cpu, sensors.wholeCpu, sensors.cpuTemperature(), sensors.gpu(), sensors.gpuTemperature(), level, temperature, watts);
    }

    /** In src/sensors.rs. NaN means the device does not tell. */
    private static native void publish(float cpu, boolean wholeCpu, float cpuTemperature, float gpu, float gpuTemperature,
            float battery, float batteryTemperature, float watts);
}

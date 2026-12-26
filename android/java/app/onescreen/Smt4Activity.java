package app.onescreen;

import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.util.Log;
import android.view.KeyEvent;

import org.libsdl.app.PadRelease;
import org.libsdl.app.SDLActivity;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Shows SMT IV, which runs on an engine of its own. MainActivity supplies the same files as for the others. */
public final class Smt4Activity extends SDLActivity {
    private final Handler handler = new Handler(Looper.getMainLooper());
    /** Quit to the launcher, also when the game was started without it. */
    boolean toLauncher;
    private List<String> files;
    private Hotkey hotkey;
    private SensorFeed sensors;
    private boolean menu;
    /** When the game last went on, or 0 while it is paused. */
    private long since;

    @Override
    protected void onCreate(Bundle state) {
        files = Arrays.asList(getIntent().getStringArrayExtra(GameActivity.FILES));
        configure();
        hotkey = new Hotkey(new GameSettings(data(), Smt4.TITLE));
        sensors = new SensorFeed(this);
        super.onCreate(state);
        if (!mBrokenLibraries) {
            // The game only starts once there is a surface.
            Smt4.environment("HOME", Environment.getExternalStorageDirectory().getPath(), "TMPDIR", option("cache"),
                    "XDG_CACHE_HOME", option("shaders"), "RUST_BACKTRACE", "1",
                    "MASAKADO_LOG", getIntent().getStringExtra(GameActivity.LOG), "MASAKADO_LIBS", option("libraries") + "/");
            if (!option("driver").isEmpty()) {
                Smt4.environment("MASAKADO_DRIVER", option("driver"));
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Handhelds and other apps float icons over games. Not over this one.
            getWindow().setHideOverlayWindows(true);
        }
    }

    private String option(String name) {
        int at = files.indexOf(name);
        return at < 0 ? "" : files.get(at + 1);
    }

    String name() {
        return option("name");
    }

    /** All games' data. This one's is in a folder in it. */
    File data() {
        return new File(option("data"));
    }

    private void configure() {
        try {
            Smt4.configure(data());
        } catch (IOException e) {
            // The game goes on with what it knew before.
            Log.w("Hingeless", e);
        }
    }

    @Override
    protected String[] getLibraries() {
        return new String[] {"SDL3", "smt4"};
    }

    @Override
    protected String[] getArguments() {
        return Smt4.arguments(data(), files).toArray(new String[0]);
    }

    /** Only while the overlay shows them. Broken libraries have nothing to call. */
    private void readSensors() {
        sensors.run(!mBrokenLibraries && new GameSettings(data(), Smt4.TITLE).get("performance_overlay", false));
    }

    @Override
    protected void onResume() {
        super.onResume();
        readSensors();
        if (!menu) {
            since = SystemClock.elapsedRealtime();
        }
    }

    @Override
    protected void onPause() {
        remember();
        sensors.run(false);
        super.onPause();
    }

    /** A shortcut to another game, while this one is open. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (!isFinishing()) {
            Switch.ask(this, name(), Smt4.TITLE, intent, this::finish);
        }
    }

    private void remember() {
        if (since != 0 && mSurface != null) {
            Library.leave(this, handler, mSurface, Smt4.TITLE, SystemClock.elapsedRealtime() - since);
        }
        since = 0;
    }

    // ---- The menu ----

    /** The game pauses itself for this key, then asks for the menu below. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (hotkey.pressed(event)) {
            press(KeyEvent.KEYCODE_F6);
        }
        return super.dispatchKeyEvent(event);
    }

    private static void press(int key) {
        onNativeKeyDown(key);
        onNativeKeyUp(key);
    }

    /** From pause_menu in smt4/src/desktop/menu.rs, which waits for the answer. */
    @Override
    protected boolean onUnhandledMessage(int command, Object param) {
        if (command != COMMAND_USER || isFinishing()) {
            return false;
        }
        List<Integer> held = new ArrayList<>(hotkey.held);
        hotkey.held.clear();
        remember();
        menu = true;
        new Smt4Menu(this, new Smt4(Arrays.asList(getArguments()), true), hotkey, answer -> {
            menu = false;
            since = SystemClock.elapsedRealtime();
            configure();
            hotkey.held.clear();
            hotkey.load(new GameSettings(data(), Smt4.TITLE));
            // The menu had the focus when these were let go.
            PadRelease.all(held);
            readSensors();
            press(answer);
        }).show();
        return true;
    }

    /** SDL calls this once the game has ended. */
    @Override
    public void finish() {
        if (toLauncher) {
            toLauncher = false;
            startActivity(new Intent(MainActivity.MENU, null, this, MainActivity.class));
        }
        super.finish();
    }

    @Override
    protected void onDestroy() {
        // SDL asks the game to quit and waits for it here.
        super.onDestroy();
        if (isFinishing()) {
            Process.killProcess(Process.myPid());
        }
    }
}

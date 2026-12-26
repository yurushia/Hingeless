package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Shows the native game. MainActivity supplies its files. */
public final class GameActivity extends Activity implements SurfaceHolder.Callback {
    /** Names and values in turn, as game.rs reads them. */
    static final String FILES = "files";
    static final String LOG = "log";
    static final String DRIVER = "driver";

    /** Settings that game.rs reads, and what they are without a choice. */
    private static final String[] SETTINGS = {"resolution", "4", "aspect", "16:9", "glow", "false", "frame_rate", "30", "hd_textures", "true",
            "panel_size", "100", "volume", "100", "mute", "false"};

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable tick = this::tick;
    private File data;
    private Hotkey hotkey;
    private Pad pad;
    private Overlay overlay;
    private TextView message;
    private GameMenu menu;
    private boolean bottom;
    private boolean started;
    private boolean over;
    /** When the game last went on, or 0 while it is paused. */
    private long since;
    private SurfaceView surface;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        getWindow().getAttributes().layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Handhelds and other apps float icons over games. Not over this one.
            getWindow().setHideOverlayWindows(true);
        }
        data = new File(option("data"));
        pad = new Pad(new GameSettings(data, title()));
        hotkey = new Hotkey(new GameSettings(data, title()));

        FrameLayout root = new FrameLayout(this);
        surface = new SurfaceView(this);
        surface.getHolder().addCallback(this);
        root.addView(surface);
        overlay = new Overlay(this, getIntent().getStringExtra(DRIVER));
        root.addView(overlay);
        message = new TextView(this);
        message.setTextAppearance(R.style.Muted);
        message.setTextSize(17);
        message.setText("Getting the game ready…");
        root.addView(message, new FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER));
        setContentView(root);
        overlay.load(new GameSettings(data, title()));
        try {
            Library.loadKits(data);
            Native.log(getIntent().getStringExtra(LOG));
            Native.start(settings());
            started = true;
            handler.post(tick);
        } catch (IOException e) {
            fail(e.getMessage());
        }
    }

    private String option(String name) {
        List<String> files = Arrays.asList(getIntent().getStringArrayExtra(FILES));
        int at = files.indexOf(name);
        return at < 0 ? "" : files.get(at + 1);
    }

    String title() {
        return option("title");
    }

    String name() {
        return option("name");
    }

    File data() {
        return data;
    }

    private String[] settings() {
        List<String> all = new ArrayList<>(Arrays.asList(getIntent().getStringArrayExtra(FILES)));
        GameSettings settings = new GameSettings(data, title());
        for (int i = 0; i < SETTINGS.length; i += 2) {
            all.addAll(Arrays.asList(SETTINGS[i], settings.get(SETTINGS[i], SETTINGS[i + 1])));
        }
        return all.toArray(new String[0]);
    }

    // ---- What the game says ----

    private void tick() {
        String state = Native.state();
        message.setVisibility(state.equals("starting") ? TextView.VISIBLE : TextView.GONE);
        if (state.equals("ended")) {
            over = true;
            finish();
            return;
        }
        if (state.startsWith("failed")) {
            fail(state.substring(state.indexOf('\n') + 1));
            return;
        }
        String notice = Native.notice();
        if (!notice.isEmpty()) {
            Toast.makeText(this, notice, Toast.LENGTH_SHORT).show();
        }
        overlay.refresh();
        handler.postDelayed(tick, 250);
    }

    private void fail(String why) {
        over = true;
        Rows.show(new AlertDialog.Builder(this).setTitle("The game stopped").setMessage(why).setCancelable(false)
                .setPositiveButton("Close", (dialog, which) -> finish()));
    }

    // ---- The window ----

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (started) {
            Native.surface(holder.getSurface());
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        if (started) {
            Native.surface(null);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            WindowInsetsController bars = getWindow().getInsetsController();
            if (bars != null) {
                bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                bars.hide(WindowInsets.Type.systemBars());
            }
        } else {
            // Whatever took the focus also gets the releases.
            release();
        }
    }

    /** A shortcut to a game, while this one is open. Two cannot run at once. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (!over) {
            Switch.ask(this, name(), title(), intent, () -> {
                over = true;
                finish();
            });
        }
    }

    private void release() {
        pad.release();
        hotkey.held.clear();
        if (started) {
            pad.send();
            Native.touch(0, 0, false);
        }
    }

    /** For the library: how long this game was played, and the scene it was left at. */
    private void remember() {
        if (since == 0 || over) {
            return;
        }
        Library.leave(this, handler, surface, title(), SystemClock.elapsedRealtime() - since);
        since = 0;
    }

    private void proceed() {
        Native.command(Native.RESUME);
        overlay.run(true);
        since = SystemClock.elapsedRealtime();
    }

    @Override
    protected void onPause() {
        super.onPause();
        remember();
        release();
        overlay.run(false);
        if (started) {
            Native.command(Native.PAUSE);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (started && menu == null) {
            proceed();
        }
    }

    // ---- Controls ----

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (hotkey.pressed(event)) {
            openMenu();
            return true;
        }
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        if (event.getKeyCode() == KeyEvent.KEYCODE_BACK) {
            if (!down && !event.isCanceled()) {
                openMenu();
            }
            return true;
        }
        if (pad.key(event.getKeyCode(), down)) {
            sendPad();
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (pad.motion(event)) {
            sendPad();
            return true;
        }
        return super.dispatchGenericMotionEvent(event);
    }

    private void sendPad() {
        if (!started) {
            return;
        }
        pad.send();
        boolean pressed = (pad.buttons() & Pad.Control.BOTTOM.bit) != 0;
        if (pressed && !bottom) {
            Native.command(Native.BOTTOM);
        }
        bottom = pressed;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (started) {
            int action = event.getActionMasked();
            Native.touch(event.getX(), event.getY(), action != MotionEvent.ACTION_UP && action != MotionEvent.ACTION_CANCEL);
        }
        return true;
    }

    // ---- The menu ----

    private void openMenu() {
        if (menu != null || !started || over) {
            return;
        }
        remember();
        release();
        Native.command(Native.PAUSE);
        overlay.run(false);
        menu = new GameMenu(this, hotkey, this::closed);
        menu.show();
    }

    private void closed(int answer) {
        menu = null;
        if (over) {
            return;
        }
        GameSettings settings = new GameSettings(data, title());
        pad.load(settings);
        hotkey.load(settings);
        overlay.load(settings);
        release();
        Native.configure(settings());
        if (answer != Native.RESUME) {
            Native.command(answer);
        }
        proceed();
    }

    /** Quit to the launcher, also when the game was started without it. */
    void toLauncher() {
        startActivity(new Intent(MainActivity.MENU, null, this, MainActivity.class));
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacks(tick);
        overlay.run(false);
        super.onDestroy();
        if (isFinishing()) {
            if (started) {
                // Let the game put its files away.
                Native.command(Native.QUIT);
                long until = SystemClock.uptimeMillis() + 2000;
                for (String state = Native.state(); (state.equals("running") || state.equals("starting")) && SystemClock.uptimeMillis() < until; state = Native.state()) {
                    SystemClock.sleep(20);
                }
            }
            // One process per run. A GPU driver cannot be unloaded once chosen.
            Process.killProcess(Process.myPid());
        }
    }
}

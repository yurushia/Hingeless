package app.onescreen;

import android.view.Surface;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;

/** The engine, in android/native. */
final class Native {
    /** The numbers of game.rs's commands. */
    static final int PAUSE = 0;
    static final int RESUME = 1;
    static final int BOTTOM = 2;
    static final int QUICK_SAVE = 3;
    static final int QUICK_LOAD = 4;
    static final int RESTART = 5;
    static final int QUIT = 6;

    private Native() {
    }

    static void load() throws IOException {
        try {
            System.loadLibrary("hingeless");
        } catch (UnsatisfiedLinkError e) {
            throw new IOException("Hingeless's engine cannot start on this device. It needs a 64-bit ARM processor.\n\n" + e.getMessage(), e);
        }
    }

    /** The pairs are names and values that belong to this operation. See manage.rs. */
    static Object ask(String operation, Object... pairs) throws IOException {
        load();
        try {
            JSONObject request = new JSONObject().put("op", operation);
            for (int i = 0; i < pairs.length; i += 2) {
                request.put((String) pairs[i], pairs[i + 1]);
            }
            JSONObject answer = new JSONObject(ask(request.toString()));
            if (answer.has("error")) {
                throw new IOException(answer.getString("error"));
            }
            return answer.isNull("value") ? null : answer.get("value");
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    private static native String ask(String request);

    /** Files unpacked by the install that is running. */
    static native int progress();

    static native void cancel();

    static native void log(String path);

    static native void start(String[] settings);

    static native void configure(String[] settings);

    static native void surface(Surface surface);

    static native void input(int buttons, float leftX, float leftY, float rightX, float rightY);

    static native void touch(float x, float y, boolean down);

    static native void command(int command);

    static native String state();

    static native String notice();

    static native int stats(float[] now, float[] frames);
}

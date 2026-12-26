package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.SystemClock;
import android.view.WindowManager;
import android.widget.Button;

import java.io.IOException;
import java.util.function.Consumer;
import java.util.function.IntSupplier;

/** Slow work with a dialog in front, so storage never blocks the screen. */
final class Work {
    interface Job {
        /** Returns what to tell the player, or null for nothing. */
        String run(Consumer<String> status) throws IOException;
    }

    private Work() {
    }

    static void run(Activity activity, String title, Job job, Runnable after) {
        run(activity, title, null, job, after);
    }

    /** With a way to cancel, the dialog also counts the files unpacked. */
    static void run(Activity activity, String title, Runnable cancel, Job job, Runnable after) {
        run(activity, title, cancel, Native::progress, job, after);
    }

    /** Without a count of files, the job says how far it is. */
    static void run(Activity activity, String title, Runnable cancel, IntSupplier progress, Job job, Runnable after) {
        AlertDialog.Builder builder = new AlertDialog.Builder(activity).setTitle(title).setMessage("Working…").setCancelable(false);
        if (cancel != null) {
            builder.setNegativeButton(android.R.string.cancel, null);
        }
        AlertDialog wait = Rows.show(builder);
        wait.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (cancel != null) {
            Button button = wait.getButton(AlertDialog.BUTTON_NEGATIVE);
            // Stay until the work has really stopped.
            button.setOnClickListener(view -> {
                cancel.run();
                button.setEnabled(false);
            });
            button.post(new Runnable() {
                @Override
                public void run() {
                    if (wait.isShowing()) {
                        int files = progress != null ? progress.getAsInt() : 0;
                        if (!button.isEnabled()) {
                            wait.setMessage("Stopping…");
                        } else if (progress != null) {
                            wait.setMessage(files == 0 ? "Working… Large files take a few minutes." : String.format("%,d files done", files));
                        }
                        button.postDelayed(this, 250);
                    }
                }
            });
        }
        long[] shown = {0};
        Consumer<String> status = text -> {
            long now = SystemClock.uptimeMillis();
            if (now - shown[0] >= 250) {
                shown[0] = now;
                activity.runOnUiThread(() -> wait.setMessage(text));
            }
        };
        new Thread(() -> {
            String result;
            try {
                result = job.run(status);
            } catch (IOException | RuntimeException e) {
                result = e.getMessage() != null ? e.getMessage() : e.toString();
            }
            String text = result;
            activity.runOnUiThread(() -> {
                if (activity.isDestroyed()) {
                    return;
                }
                wait.dismiss();
                after.run();
                if (text != null) {
                    Rows.message(activity, title, text);
                }
            });
        }).start();
    }
}

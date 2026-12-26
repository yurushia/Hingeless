package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.provider.Settings;
import android.util.Log;
import android.view.ViewGroup;

import java.io.File;
import java.io.IOException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BooleanSupplier;

/** Hingeless updating itself from its project page. Android asks before it installs, and only takes an APK with the same signature. */
final class Update {
    static final String TYPE = "application/vnd.android.package-archive";
    /** The newest version seen, whether to look without being asked, and when that was last done. */
    private static final String SEEN = "update_seen";
    private static final String LOOK = "update_look";
    private static final String LOOKED = "update_looked";
    private static final long DAY = 24L * 60 * 60 * 1000;
    private static final int NOTES = 600;

    private final Activity activity;
    private final SharedPreferences prefs;
    private final BooleanSupplier playing;
    /** Shows again what depends on the newest version. */
    private final Runnable changed;
    /** The one to go on with once Android lets this app install. */
    private Release allowing;

    Update(Activity activity, SharedPreferences prefs, BooleanSupplier playing, Runnable changed) {
        this.activity = activity;
        this.prefs = prefs;
        this.playing = playing;
        this.changed = changed;
    }

    static File file(Context context) {
        return new File(context.getCacheDir(), "update.apk");
    }

    private String installed() {
        try {
            return activity.getPackageManager().getPackageInfo(activity.getPackageName(), 0).versionName.split("-")[0];
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e);
        }
    }

    /** The newer version there is, or null. */
    String ready() {
        String seen = prefs.getString(SEEN, "");
        return Release.newer(seen, installed()) ? seen : null;
    }

    void rows(Section page, ViewGroup group) {
        page.row(group, "Update Hingeless", this::ask, detail -> {
            String ready = ready();
            detail.setText(ready != null ? ready + " is ready. This is " + installed() : "This is " + installed());
        });
        page.row(group, "Look for updates once a day", () -> {
            prefs.edit().putBoolean(LOOK, !prefs.getBoolean(LOOK, true)).apply();
            page.refresh();
        }, detail -> detail.setText(prefs.getBoolean(LOOK, true) ? "On, at GitHub" : "Off. Only when you tap Update"));
    }

    /** Quietly, once a day. Without a connection it tries again at the next start. */
    void look() {
        if (ready() == null) {
            // From the last update, or one that was never installed.
            file(activity).delete();
        }
        long now = System.currentTimeMillis();
        if (!prefs.getBoolean(LOOK, true) || Math.abs(now - prefs.getLong(LOOKED, 0)) < DAY) {
            return;
        }
        new Thread(() -> {
            try {
                Release newest = Release.newest();
                prefs.edit().putLong(LOOKED, now).apply();
                activity.runOnUiThread(() -> saw(newest));
            } catch (IOException | RuntimeException e) {
                Log.i("Hingeless", "No answer about updates: " + e.getMessage());
            }
        }).start();
    }

    private void saw(Release newest) {
        prefs.edit().putString(SEEN, newest != null ? newest.version : "").apply();
        if (!activity.isDestroyed()) {
            changed.run();
        }
    }

    /** The player tapped the button. */
    void ask() {
        Release[] found = {null};
        Work.run(activity, "Update Hingeless", status -> {
            status.accept("Looking at GitHub…");
            found[0] = Release.newest();
            return found[0] != null && Release.newer(found[0].version, installed()) ? null : "This is the newest version, " + installed() + ".";
        }, () -> {
            Release newest = found[0];
            if (newest == null) {
                return;
            }
            saw(newest);
            if (Release.newer(newest.version, installed())) {
                String notes = newest.notes.length() > NOTES ? newest.notes.substring(0, NOTES).trim() + "…" : newest.notes;
                Rows.show(new AlertDialog.Builder(activity).setTitle("Hingeless " + newest.version + " is ready")
                        .setMessage((notes.isEmpty() ? "" : notes + "\n\n") + String.format("%.0f MB. Your games, saves and settings stay.", newest.size / 1e6))
                        .setPositiveButton("Update", (dialog, which) -> start(newest))
                        .setNegativeButton("Not now", null));
            }
        });
    }

    private void start(Release release) {
        if (playing.getAsBoolean()) {
            Rows.message(activity, "A game is still open", "Save and quit it first. An update closes it.");
        } else if (activity.getPackageManager().canRequestPackageInstalls()) {
            download(release);
        } else {
            Rows.show(new AlertDialog.Builder(activity).setTitle("Allow updates")
                    .setMessage("Android needs your permission once before Hingeless can install its updates. Turn on the switch on the next screen, then go back.")
                    .setPositiveButton("Open settings", (dialog, which) -> {
                        allowing = release;
                        activity.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.getPackageName())));
                    })
                    .setNegativeButton(android.R.string.cancel, null));
        }
    }

    /** Back in the app, maybe from Android's settings. */
    void resumed() {
        Release release = allowing;
        allowing = null;
        if (release != null && activity.getPackageManager().canRequestPackageInstalls()) {
            download(release);
        }
    }

    private void download(Release release) {
        AtomicBoolean stopped = new AtomicBoolean();
        boolean[] done = {false};
        Work.run(activity, "Update Hingeless", () -> stopped.set(true), null, status -> {
            try {
                release.fetch(file(activity), bytes -> status.accept("Downloading, " + 100 * bytes / release.size + "%"), stopped::get);
            } catch (Release.Stopped e) {
                return null;
            }
            PackageInfo update = activity.getPackageManager().getPackageArchiveInfo(file(activity).getPath(), 0);
            if (update == null || !update.packageName.equals(activity.getPackageName())) {
                file(activity).delete();
                throw new IOException("The download is not Hingeless.");
            }
            done[0] = true;
            return null;
        }, () -> {
            if (done[0]) {
                activity.startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(UpdateFile.URI, TYPE)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
            }
        });
    }
}

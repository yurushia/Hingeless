package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;

import java.util.Arrays;
import java.util.List;

/** Another game is started while one is open. Two cannot run at once. */
final class Switch {
    private Switch() {
    }

    /** The intent is the other game's start. Quitting comes before MainActivity starts that one. */
    static void ask(Activity activity, String name, String title, Intent intent, Runnable quit) {
        List<String> files = Arrays.asList(intent.getStringArrayExtra(GameActivity.FILES));
        String other = files.get(files.indexOf("title") + 1);
        if (other.equals(title)) {
            return;
        }
        Rows.show(new AlertDialog.Builder(activity).setTitle(name + " is still open")
                .setMessage("Quit it and start " + files.get(files.indexOf("name") + 1) + "? Progress since your last save is lost.")
                .setPositiveButton("Keep playing", null)
                .setNegativeButton("Quit and start", (dialog, which) -> {
                    activity.startActivity(new Intent(MainActivity.SWITCH, null, activity, MainActivity.class).putExtra(MainActivity.TITLE, other)
                            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP));
                    quit.run();
                }));
    }
}

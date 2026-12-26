package app.onescreen;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.text.format.Formatter;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.TextView;

import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

/** Picks a file or folder. It works with a controller and returns real paths, which Android's picker does not. */
final class Browser {
    /** Where the last file came from. The next one is often beside it. */
    private static File last;

    final Activity activity;
    final Consumer<String> done;
    final List<String> extensions;
    final AlertDialog dialog;
    final View view;
    final ListView list;
    final ArrayAdapter<File> entries;
    /** Null shows the list of storage devices. */
    File folder;

    /** Without extensions it picks a folder. */
    Browser(Activity activity, String title, Consumer<String> done, String... extensions) {
        this.activity = activity;
        this.done = done;
        this.extensions = Arrays.asList(extensions);
        view = activity.getLayoutInflater().inflate(R.layout.browser, null);
        list = view.findViewById(R.id.entries);
        entries = new ArrayAdapter<File>(activity, R.layout.browser_row, R.id.title) {
            @Override
            public View getView(int position, View reused, ViewGroup parent) {
                View row = super.getView(position, reused, parent);
                File entry = getItem(position);
                boolean up = position == 0 && !top();
                ((TextView) row.findViewById(R.id.title)).setText(up ? "Up one folder" : name(activity, entry));
                ((ImageView) row.findViewById(R.id.icon)).setImageResource(up ? R.drawable.ic_up
                        : entry.isFile() ? R.drawable.ic_file : R.drawable.ic_folder);
                TextView detail = row.findViewById(R.id.detail);
                detail.setVisibility(!up && entry.isFile() ? View.VISIBLE : View.GONE);
                detail.setText(up ? "" : Formatter.formatShortFileSize(activity, entry.length()));
                return row;
            }
        };
        list.setAdapter(entries);
        // Leave room for the title and the button on short screens.
        list.getLayoutParams().height = activity.getResources().getDisplayMetrics().heightPixels / 2;
        AlertDialog.Builder builder = new AlertDialog.Builder(activity).setTitle(title).setView(view)
                .setNegativeButton(android.R.string.cancel, null);
        if (this.extensions.isEmpty()) {
            builder.setPositiveButton("Use this folder", (shown, which) -> {
                // The next one is often beside this one.
                last = volumes(activity).contains(folder) ? folder : folder.getParentFile();
                done.accept(folder.getPath());
            });
        }
        dialog = builder.create();
        list.setOnItemClickListener((parent, row, position, id) -> open(entries.getItem(position), position == 0 && !top()));
        // Back leaves the folder first, then the browser.
        dialog.setOnKeyListener((shown, key, event) -> {
            if (key != KeyEvent.KEYCODE_BACK || top()) {
                return false;
            }
            if (event.getAction() == KeyEvent.ACTION_UP && !event.isCanceled()) {
                open(entries.getItem(0), true);
            }
            return true;
        });
        List<File> volumes = volumes(activity);
        dialog.show();
        Rows.focus(list);
        File downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
        File start = last != null ? last : this.extensions.contains("zip") ? downloads : null;
        show(start != null && start.isDirectory() ? start : volumes.size() == 1 ? volumes.get(0) : null, null);
        // A controller needs a highlighted entry from the start.
        list.post(() -> {
            list.requestFocus();
            list.setSelection(0);
        });
    }

    boolean top() {
        List<File> volumes = volumes(activity);
        return folder == null || (volumes.size() == 1 && volumes.contains(folder));
    }

    /** The entry above a storage device stands for the list of devices. */
    void open(File entry, boolean up) {
        if (up) {
            show(volumes(activity).contains(folder) ? null : entry, folder);
        } else if (entry.isDirectory()) {
            show(entry, null);
        } else {
            last = folder;
            dialog.dismiss();
            done.accept(entry.getPath());
        }
    }

    void show(File next, File from) {
        folder = next;
        Button use = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
        if (use != null) {
            use.setEnabled(folder != null);
        }
        entries.clear();
        boolean readable = true;
        if (folder == null) {
            entries.addAll(volumes(activity));
        } else {
            if (!top()) {
                entries.add(folder.getParentFile());
            }
            File[] children = folder.listFiles(f -> !f.isHidden() && (f.isDirectory()
                    || extensions.contains(f.getName().replaceAll(".*\\.", "").toLowerCase(Locale.ROOT))));
            readable = children != null;
            if (readable) {
                Arrays.sort(children, (a, b) -> a.isDirectory() != b.isDirectory()
                        ? (a.isDirectory() ? -1 : 1) : a.getName().compareToIgnoreCase(b.getName()));
                entries.addAll(children);
            }
        }
        ((TextView) view.findViewById(R.id.path)).setText(folder == null ? "Storage" : location(activity, folder));
        TextView empty = view.findViewById(R.id.empty);
        empty.setText(!readable ? "Android does not allow access to this folder"
                : extensions.isEmpty() ? "No folders here" : "No folders or ." + String.join(", .", extensions) + " files here");
        empty.setVisibility(entries.getCount() == (top() ? 0 : 1) ? View.VISIBLE : View.GONE);
        // Going up returns to the folder just left.
        list.setSelection(from != null ? Math.max(entries.getPosition(from), 0) : 0);
    }

    static List<File> volumes(Context context) {
        List<File> found = new ArrayList<>();
        for (StorageVolume volume : context.getSystemService(StorageManager.class).getStorageVolumes()) {
            if (volume.getDirectory() != null) {
                found.add(volume.getDirectory());
            }
        }
        return found;
    }

    /** "Internal shared storage" says more than /storage/emulated/0. */
    static String name(Context context, File file) {
        for (StorageVolume volume : context.getSystemService(StorageManager.class).getStorageVolumes()) {
            if (file.equals(volume.getDirectory())) {
                return volume.getDescription(context);
            }
        }
        return file.getName();
    }

    static String location(Context context, File folder) {
        String path = name(context, folder);
        for (File volume = folder; !volumes(context).contains(volume); ) {
            volume = volume.getParentFile();
            if (volume == null) {
                // The storage device is gone, and its name with it.
                return folder.getPath();
            }
            path = name(context, volume) + " / " + path;
        }
        return path;
    }
}

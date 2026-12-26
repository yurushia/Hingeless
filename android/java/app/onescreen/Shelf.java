package app.onescreen;

import android.app.Activity;
import android.content.res.Configuration;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;

/** The games of library.xml, in one of three views. A tap plays, and holding opens the game's page. */
final class Shelf {
    static final String GRID = "grid";
    static final String BANNER = "banner";
    static final String LIST = "list";
    static final String[] VIEWS = {GRID, BANNER, LIST};
    static final String[] VIEW_NAMES = {"Grid", "Banner, one large game at a time", "List"};
    private static final int[] VIEW_ICONS = {R.drawable.ic_grid, R.drawable.ic_banner, R.drawable.ic_list};
    /** More dots than this say less than a number. */
    private static final int DOTS = 12;

    private final Activity activity;
    private final Library library;
    private final BooleanSupplier readable;
    private final Consumer<String> play;
    private final Consumer<String> open;
    private final Tiles tiles;
    private final Banner banner;
    /** The games in their order, and how they are shown. */
    private List<String> shown = new ArrayList<>();
    private String view = "";
    private float shape = Cover.WIDE;

    Shelf(Activity activity, Library library, BooleanSupplier readable, Consumer<String> play, Consumer<String> open) {
        this.activity = activity;
        this.library = library;
        this.readable = readable;
        this.play = play;
        this.open = open;
        tiles = activity.findViewById(R.id.shelf);
        banner = activity.findViewById(R.id.banner);
        banner.onTurned(page -> foot(shown.get(page)));
    }

    boolean empty() {
        return shown.isEmpty();
    }

    /** The highlighted game, or null. */
    String focused() {
        if (view.equals(BANNER)) {
            return shown.isEmpty() ? null : shown.get(banner.page());
        }
        int at = tiles.indexOfChild(tiles.getFocusedChild());
        return at < 0 ? null : shown.get(at);
    }

    void focus() {
        ViewGroup games = view.equals(BANNER) ? banner.pages() : tiles;
        Rows.focus(shown.isEmpty() ? activity.findViewById(R.id.first) : games.getChildAt(view.equals(BANNER) ? banner.page() : 0));
    }

    /** L and R turn the banner's pages. */
    boolean turn(KeyEvent event) {
        boolean right = event.getKeyCode() == KeyEvent.KEYCODE_BUTTON_R1;
        if (!view.equals(BANNER) || !right && event.getKeyCode() != KeyEvent.KEYCODE_BUTTON_L1) {
            return false;
        }
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            banner.go(banner.page() + (right ? 1 : -1), true);
        }
        return true;
    }

    void show(String wanted) {
        List<String> games = library.games();
        float before = shape;
        shape = Cover.shape(library);
        if (wanted.equals(LIST)) {
            tiles.shape(1, pixels(72));
        } else {
            grid();
        }
        if (!games.equals(shown) || !wanted.equals(view) || shape != before) {
            boolean highlight = tiles.hasFocus() || banner.hasFocus() || shown.isEmpty();
            boolean same = games.equals(shown);
            String last = focused();
            shown = games;
            view = wanted;
            tiles.removeAllViews();
            banner.pages().removeAllViews();
            for (String title : games) {
                add(title);
            }
            // Another view of the same games stays at the same one.
            banner.go(same && last != null ? games.indexOf(last) : 0, false);
            if (highlight && !games.isEmpty()) {
                focus();
            }
        }
        for (int i = 0; i < games.size(); i++) {
            describe((view.equals(BANNER) ? banner.pages() : tiles).getChildAt(i), games.get(i));
        }
        boolean one = view.equals(BANNER);
        visible(R.id.empty, games.isEmpty());
        visible(R.id.games, !games.isEmpty() && !one);
        visible(R.id.banner, !games.isEmpty() && one);
        visible(R.id.dots, games.size() > 1 && one);
        visible(R.id.foot, !games.isEmpty());
        visible(R.id.view, !games.isEmpty());
        for (int i = 0; i < VIEWS.length; i++) {
            if (VIEWS[i].equals(view)) {
                ((ImageView) activity.findViewById(R.id.view)).setImageResource(VIEW_ICONS[i]);
            }
        }
        if (!games.isEmpty()) {
            foot(focused() != null ? focused() : games.get(0));
        }
    }

    private void visible(int id, boolean on) {
        activity.findViewById(id).setVisibility(on ? View.VISIBLE : View.GONE);
    }

    private int pixels(float dp) {
        return Math.round(dp * activity.getResources().getDisplayMetrics().density);
    }

    /** Four beside each other, or two on a phone held upright. With room for the cursor around each. */
    private void grid() {
        int width = activity.getResources().getConfiguration().screenWidthDp;
        int columns = width >= 600 ? 4 : 2;
        float each = (width - 68f - 8 * (columns - 1)) / columns;
        tiles.shape(columns, pixels((each - 12) / shape + 12));
    }

    private void add(String title) {
        ViewGroup games = view.equals(BANNER) ? banner.pages() : tiles;
        View game = activity.getLayoutInflater().inflate(view.equals(BANNER) ? R.layout.banner_page : view.equals(LIST) ? R.layout.list_row : R.layout.cover, games, false);
        game.setOnClickListener(pressed -> play.accept(title));
        game.setOnLongClickListener(held -> {
            open.accept(title);
            return true;
        });
        View more = game.findViewById(R.id.more);
        if (more != null) {
            more.setFocusable(false);
            more.setOnClickListener(pressed -> open.accept(title));
        }
        View frame = game.findViewById(R.id.frame);
        if (frame != null) {
            Configuration screen = activity.getResources().getConfiguration();
            float height = Math.min(Math.max(140, screen.screenHeightDp - 190), (screen.screenWidthDp - 60) / shape);
            frame.setLayoutParams(new FrameLayout.LayoutParams(pixels(height * shape), pixels(height), android.view.Gravity.CENTER));
        }
        game.setOnFocusChangeListener((changed, on) -> {
            light(changed, title, on);
            if (on && !view.equals(BANNER)) {
                foot(title);
            }
        });
        games.addView(game);
    }

    private boolean gone(String title) {
        return library.file(title, Library.GAME) == null && readable.getAsBoolean();
    }

    private void light(View game, String title, boolean on) {
        Cover.light(game, gone(title), on || !view.equals(GRID));
    }

    private String about(String title) {
        return gone(title) ? "File missing" : library.history(title);
    }

    private void describe(View game, String title) {
        Cover.fill(game, library, title, view.equals(LIST), view.equals(LIST) ? Cover.WIDE : shape);
        light(game, title, game.isFocused());
        if (view.equals(LIST)) {
            ((TextView) game.findViewById(R.id.name)).setText(library.name(title));
            TextView detail = game.findViewById(R.id.detail);
            detail.setText(about(title));
            detail.setTextColor(activity.getColor(gone(title) ? R.color.warning : R.color.muted));
        }
        game.setContentDescription(library.name(title) + ". " + about(title));
    }

    /** The highlighted game's name, as the covers alone do not always say it. */
    private void foot(String title) {
        TextView playing = activity.findViewById(R.id.playing);
        TextView about = activity.findViewById(R.id.about);
        // A list says all of this in its rows.
        playing.setText(view.equals(LIST) ? "" : library.name(title));
        about.setText(view.equals(LIST) ? "" : about(title));
        about.setTextColor(activity.getColor(gone(title) ? R.color.warning : R.color.muted));
        TextView keys = activity.findViewById(R.id.keys);
        Pad.keys(keys, "A", "Play", "X", "Game page");
        if (keys.getVisibility() == View.GONE) {
            keys.setVisibility(View.VISIBLE);
            keys.setText("Hold a game for its page");
        }
        if (view.equals(BANNER)) {
            dots();
        }
    }

    private void dots() {
        TextView dots = activity.findViewById(R.id.dots);
        int count = shown.size();
        if (count > DOTS) {
            dots.setText(banner.page() + 1 + " / " + count);
            return;
        }
        SpannableString text = new SpannableString(String.join("  ", java.util.Collections.nCopies(count, "●")));
        text.setSpan(new ForegroundColorSpan(activity.getColor(R.color.text)), banner.page() * 3, banner.page() * 3 + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        dots.setText(text);
    }
}

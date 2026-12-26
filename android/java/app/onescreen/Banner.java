package app.onescreen;

import android.content.Context;
import android.util.AttributeSet;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.HorizontalScrollView;

import java.util.function.IntConsumer;

/** Pages as wide as itself, side by side in its only child. It always comes to rest on one of them. */
final class Banner extends HorizontalScrollView {
    /** In dp for each second. A swipe slower than this goes by where it ends. */
    private static final int SWIPE = 300;

    private int page;
    private boolean swiped;
    private IntConsumer turned = page -> { };

    public Banner(Context context, AttributeSet attributes) {
        super(context, attributes);
        setHorizontalScrollBarEnabled(false);
        setOverScrollMode(OVER_SCROLL_NEVER);
    }

    void onTurned(IntConsumer turned) {
        this.turned = turned;
    }

    ViewGroup pages() {
        return (ViewGroup) getChildAt(0);
    }

    int page() {
        return page;
    }

    void go(int to, boolean smooth) {
        int next = Math.max(0, Math.min(to, pages().getChildCount() - 1));
        boolean other = next != page;
        page = next;
        if (smooth) {
            smoothScrollTo(page * getWidth(), 0);
        } else {
            scrollTo(page * getWidth(), 0);
        }
        View shown = pages().getChildAt(page);
        if (shown != null && !shown.isFocused() && (hasFocus() || other && !isInTouchMode())) {
            shown.requestFocus();
        }
        if (other) {
            turned.accept(page);
        }
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        for (int i = 0; i < pages().getChildCount(); i++) {
            pages().getChildAt(i).getLayoutParams().width = MeasureSpec.getSize(widthSpec);
        }
        super.onMeasure(widthSpec, heightSpec);
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        super.onSizeChanged(width, height, oldWidth, oldHeight);
        post(() -> scrollTo(page * getWidth(), 0));
    }

    @Override
    public void fling(int speed) {
        if (Math.abs(speed) > SWIPE * getResources().getDisplayMetrics().density) {
            swiped = true;
            go(page + (speed > 0 ? 1 : -1), true);
        }
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        swiped = false;
        boolean taken = super.onTouchEvent(event);
        if (!swiped && (event.getActionMasked() == MotionEvent.ACTION_UP || event.getActionMasked() == MotionEvent.ACTION_CANCEL)) {
            go(Math.round((float) getScrollX() / Math.max(1, getWidth())), true);
        }
        return taken;
    }

    /** One page for each press, where the scroll view would go half of one. */
    @Override
    public boolean executeKeyEvent(KeyEvent event) {
        boolean right = event.getKeyCode() == KeyEvent.KEYCODE_DPAD_RIGHT;
        if (!right && event.getKeyCode() != KeyEvent.KEYCODE_DPAD_LEFT) {
            return false;
        }
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            go(page + (right ? 1 : -1), true);
        }
        return true;
    }
}

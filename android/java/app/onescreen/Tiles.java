package app.onescreen;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;

/** Its children in lines of equal columns. A line that is not full starts at the left. */
final class Tiles extends ViewGroup {
    private final int gap;
    private int columns = 1;
    /** Of each line, in pixels. */
    private int height;

    public Tiles(Context context, AttributeSet attributes) {
        super(context, attributes);
        gap = Math.round(8 * getResources().getDisplayMetrics().density);
    }

    void shape(int columns, int height) {
        this.columns = columns;
        this.height = height;
        requestLayout();
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        int width = MeasureSpec.getSize(widthSpec);
        int wide = MeasureSpec.makeMeasureSpec((width - gap * (columns - 1)) / columns, MeasureSpec.EXACTLY);
        for (int i = 0; i < getChildCount(); i++) {
            getChildAt(i).measure(wide, MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY));
        }
        int lines = (getChildCount() + columns - 1) / columns;
        setMeasuredDimension(width, lines * height + Math.max(0, lines - 1) * gap);
    }

    @Override
    protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            int x = i % columns * (child.getMeasuredWidth() + gap);
            int y = i / columns * (height + gap);
            child.layout(x, y, x + child.getMeasuredWidth(), y + height);
        }
    }
}

package app.onescreen;

import android.content.res.Resources;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;

import org.xmlpull.v1.XmlPullParser;

/** Four thin gold corners around what is highlighted. Drawable cursor.xml names this class. */
public final class Cursor extends Drawable {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private float arm = 14;

    @Override
    public void inflate(Resources resources, XmlPullParser parser, AttributeSet attributes, Resources.Theme theme) {
        float density = resources.getDisplayMetrics().density;
        arm = 14 * density;
        paint.setStrokeWidth(2 * density);
        paint.setColor(resources.getColor(R.color.gold, theme));
    }

    @Override
    public void draw(Canvas canvas) {
        Rect in = getBounds();
        float half = paint.getStrokeWidth() / 2;
        float left = in.left + half;
        float top = in.top + half;
        float right = in.right - half;
        float bottom = in.bottom - half;
        float along = Math.min(arm, Math.min(in.width(), in.height()) / 3f);
        for (float[] corner : new float[][] {{left, top, 1, 1}, {right, top, -1, 1}, {left, bottom, 1, -1}, {right, bottom, -1, -1}}) {
            float x = corner[0];
            float y = corner[1];
            canvas.drawLine(x - half * corner[2], y, x + along * corner[2], y, paint);
            canvas.drawLine(x, y - half * corner[3], x, y + along * corner[3], paint);
        }
    }

    @Override
    public void setAlpha(int alpha) {
        paint.setAlpha(alpha);
        invalidateSelf();
    }

    @Override
    public void setColorFilter(ColorFilter filter) {
        paint.setColorFilter(filter);
        invalidateSelf();
    }

    /** Without this, one drawable cannot be part of several views. */
    @Override
    public ConstantState getConstantState() {
        return new ConstantState() {
            @Override
            public Drawable newDrawable() {
                Cursor copy = new Cursor();
                copy.arm = arm;
                copy.paint.set(paint);
                return copy;
            }

            @Override
            public int getChangingConfigurations() {
                return 0;
            }
        };
    }

    @Override
    public int getOpacity() {
        return PixelFormat.TRANSLUCENT;
    }
}

package app.onescreen;

import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.drawable.BitmapDrawable;
import android.view.View;
import android.widget.ImageView;
import android.widget.TextView;

/** Fills art.xml: a game's cover, or else its logo on a dark tint of its icon's colour, or else its icon and name. */
final class Cover {
    /** Without the highlight. */
    private static final float RESTING = 0.72f;
    private static final float MISSING = 0.35f;

    /** Width by height: of a screen, and of a 3DS box. */
    static final float WIDE = 1.63f;
    static final float BOX = 1.11f;

    private Cover() {
    }

    static void fill(View game, Library library, String title, boolean named, float shape) {
        View art = game.findViewById(R.id.art);
        ImageView picture = game.findViewById(R.id.picture);
        ImageView front = game.findViewById(R.id.logo);
        TextView words = game.findViewById(R.id.words);
        Bitmap cover = library.picture(title);
        Bitmap logo = library.logo(title);
        Bitmap icon = library.icon(title);
        float density = game.getResources().getDisplayMetrics().density;

        picture.setImageBitmap(cover);
        // One of nearly the frame's shape fills it. Any other is shown whole.
        float off = cover == null ? 1 : (float) cover.getWidth() / cover.getHeight() / shape;
        picture.setScaleType(off > 0.8f && off < 1.25f ? ImageView.ScaleType.CENTER_CROP : ImageView.ScaleType.FIT_CENTER);
        int tint = tint(icon);
        art.setBackgroundColor(tint != 0 ? tint : game.getContext().getColor(R.color.card));

        front.setVisibility(cover == null ? View.VISIBLE : View.GONE);
        if (logo != null) {
            front.setImageBitmap(logo);
        } else if (icon != null) {
            // The console's icons are 48 pixels wide, so keep their edges.
            BitmapDrawable crisp = new BitmapDrawable(game.getResources(), icon);
            crisp.setFilterBitmap(false);
            front.setImageDrawable(crisp);
        } else {
            front.setImageResource(R.drawable.ic_game);
        }
        boolean spell = cover == null && logo == null && !named;
        words.setText(library.name(title));
        words.setVisibility(spell ? View.VISIBLE : View.GONE);
        int edge = Math.round((named ? 6 : logo != null ? 16 : 24) * density);
        front.setPadding(edge, edge, edge, spell ? Math.round(44 * density) : edge);
    }

    /** The shape for all games together. A box needs more height than a logo. */
    static float shape(Library library) {
        for (String title : library.games()) {
            Bitmap cover = library.picture(title);
            if (cover != null && cover.getWidth() < cover.getHeight() * 1.3f) {
                return BOX;
            }
        }
        return WIDE;
    }

    static void light(View game, boolean gone, boolean on) {
        game.findViewById(R.id.art).setAlpha(gone ? MISSING : on ? 1 : RESTING);
    }

    /** Dark enough for any logo, or 0 without an icon. */
    private static int tint(Bitmap icon) {
        if (icon == null) {
            return 0;
        }
        float[] color = new float[3];
        Color.colorToHSV(Bitmap.createScaledBitmap(Bitmap.createScaledBitmap(icon, 4, 4, true), 1, 1, true).getPixel(0, 0), color);
        return Color.HSVToColor(new float[] {color[0], Math.min(0.4f, color[1] * 0.7f), 0.19f});
    }
}

package su.ynd.soap;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.LayerDrawable;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Вспомогательные методы нативного Holo-интерфейса Soap:
 * цвета, dp, скруглённые фоны-карточки, кнопки и заголовки.
 */
final class Ui {
    static final int BG = 0xff0a0e13;
    static final int SURFACE = 0xff111920;
    static final int SURFACE_2 = 0xff16202b;
    static final int LINE = 0xff263747;
    static final int LINE_SOFT = 0xff1b2833;
    static final int TEXT = 0xffe8eef4;
    static final int TEXT_2 = 0xffb9c6d2;
    static final int MUTED = 0xff8fa3b4;
    static final int DIM = 0xff566573;
    static final int BLUE = 0xff33b5e5;
    static final int BLUE_LIGHT = 0xff66d3f0;
    static final int ORANGE = 0xffff8800;
    static final int ORANGE_LIGHT = 0xffff9a2e;
    static final int GREEN = 0xff99cc00;
    static final int RED = 0xffff5252;
    static final int INK = 0xff04161f;

    private Ui() {
    }

    static int dp(Context ctx, float value) {
        return (int) (value * ctx.getResources().getDisplayMetrics().density + 0.5f);
    }

    static int parseColor(String hex, int fallback) {
        if (hex == null || hex.length() == 0) {
            return fallback;
        }
        try {
            return Color.parseColor(hex);
        } catch (Throwable t) {
            return fallback;
        }
    }

    static Drawable rounded(int fill, int stroke, float radiusDp, Context ctx) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(dp(ctx, radiusDp));
        if (stroke != 0) {
            g.setStroke(dp(ctx, 1), stroke);
        }
        return g;
    }

    /** Фон карточки: заливка + рамка + (опционально) цветная полоса слева. */
    static Drawable card(int fill, int stroke, Integer accent, float radiusDp, Context ctx) {
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(fill);
        bg.setCornerRadius(dp(ctx, radiusDp));
        if (stroke != 0) {
            bg.setStroke(dp(ctx, 1), stroke);
        }
        if (accent == null) {
            return bg;
        }
        GradientDrawable bar = new GradientDrawable();
        bar.setColor(accent);
        bar.setCornerRadius(dp(ctx, radiusDp));
        LayerDrawable ld = new LayerDrawable(new Drawable[]{bar, bg});
        ld.setLayerInset(0, 0, 0, 0, 0);
        // Сдвигаем фон вправо, оставляя слева акцентную полосу 3dp.
        ld.setLayerInset(1, dp(ctx, 3), 0, 0, 0);
        return ld;
    }

    static LinearLayout.LayoutParams lp(int w, int h, int mt, int mb) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(w, h);
        p.topMargin = mt;
        p.bottomMargin = mb;
        return p;
    }

    static TextView text(Context ctx, String text, float sizeSp, int color, Typeface tf) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextSize(sizeSp);
        tv.setTextColor(color);
        if (tf != null) {
            tv.setTypeface(tf);
        }
        tv.setLineSpacing(dp(ctx, 2), 1f);
        return tv;
    }

    static Button primaryButton(Context ctx, String label, Typeface tf) {
        Button b = new Button(ctx);
        b.setText(label.toUpperCase());
        b.setTextSize(13f);
        if (tf != null) {
            b.setTypeface(tf);
        }
        b.setTextColor(INK);
        b.setBackgroundResource(R.drawable.bg_button_primary);
        b.setPadding(dp(ctx, 16), dp(ctx, 8), dp(ctx, 16), dp(ctx, 8));
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        b.setMinHeight(0);
        b.setMinimumHeight(0);
        b.setSingleLine(true);
        b.setGravity(Gravity.CENTER);
        return b;
    }

    static Button ghostButton(Context ctx, String label, Typeface tf) {
        Button b = new Button(ctx);
        b.setText(label.toUpperCase());
        b.setTextSize(13f);
        if (tf != null) {
            b.setTypeface(tf);
        }
        b.setTextColor(BLUE_LIGHT);
        b.setBackgroundResource(R.drawable.bg_button_ghost);
        b.setPadding(dp(ctx, 16), dp(ctx, 8), dp(ctx, 16), dp(ctx, 8));
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        b.setMinHeight(0);
        b.setMinimumHeight(0);
        b.setSingleLine(true);
        b.setGravity(Gravity.CENTER);
        return b;
    }

    static View divider(Context ctx) {
        View v = new View(ctx);
        v.setBackgroundColor(LINE);
        return v;
    }

    static void setMargins(View v, int l, int t, int r, int b) {
        ViewGroup.LayoutParams lp = v.getLayoutParams();
        if (lp instanceof ViewGroup.MarginLayoutParams) {
            ViewGroup.MarginLayoutParams m = (ViewGroup.MarginLayoutParams) lp;
            m.setMargins(l, t, r, b);
            v.setLayoutParams(m);
        }
    }
}

package su.ynd.soap;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.TextWatcher;
import android.text.method.LinkMovementMethod;
import android.text.style.AbsoluteSizeSpan;
import android.text.style.ClickableSpan;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.text.style.UnderlineSpan;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;

/**
 * Нативный рендерер страниц Soap (замена WebView).
 *
 * Ядро на Rust отдаёт JSON-модель страницы: массив блоков
 *   begin/end (карточка), p (абзац со спанами), tabs, sp, sep —
 * где спаны это текст со стилями, ссылки-действия, картинки, поля ввода,
 * кнопки и чекбоксы. Рендерер собирает из них обычные Android-виджеты
 * (TextView, EditText, Button, ImageView) в LinearLayout внутри ScrollView.
 * Никакого WebView: текст рисуют системные TextView с Roboto, картинки —
 * ImageView, ввод — EditText.
 */
final class BlockRenderer {
    interface Host {
        String origin();

        void onAction(JSONObject act);

        void onInputChanged(String id, String value);
    }

    private final Context ctx;
    private final Host host;
    private final Typeface regular;
    private final Typeface medium;
    private final Typeface bold;
    private final LinkedHashMap<String, EditText> inputs = new LinkedHashMap<String, EditText>();
    private final Handler main = new Handler(Looper.getMainLooper());
    private String pageUrl = "";

    BlockRenderer(Context ctx, Host host) {
        this.ctx = ctx;
        this.host = host;
        MainActivity a = (ctx instanceof MainActivity) ? (MainActivity) ctx : null;
        if (a != null) {
            this.regular = a.typefaceRegular();
            this.medium = a.typefaceMedium();
            this.bold = a.typefaceBold();
        } else {
            this.regular = Typeface.SANS_SERIF;
            this.medium = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD);
            this.bold = Typeface.DEFAULT_BOLD;
        }
    }

    void setPageUrl(String url) {
        this.pageUrl = url == null ? "" : url;
    }

    LinkedHashMap<String, EditText> inputs() {
        return inputs;
    }

    /** Текущие значения полей ввода страницы: {"id": "текст"}. */
    JSONObject fields() {
        JSONObject o = new JSONObject();
        try {
            for (MapEntry e : snapshotInputs()) {
                o.put(e.key, e.value);
            }
        } catch (Throwable ignored) {
        }
        return o;
    }

    private static final class MapEntry {
        String key;
        String value;
    }

    private List<MapEntry> snapshotInputs() {
        List<MapEntry> list = new ArrayList<MapEntry>();
        for (java.util.Map.Entry<String, EditText> e : inputs.entrySet()) {
            MapEntry m = new MapEntry();
            m.key = e.getKey();
            m.value = e.getValue().getText().toString();
            list.add(m);
        }
        return list;
    }

    boolean focusInput(String id) {
        EditText et = inputs.get(id);
        if (et == null) {
            return false;
        }
        et.requestFocus();
        try {
            et.setSelection(et.getText().length());
        } catch (Throwable ignored) {
        }
        return true;
    }

    /** Добавляет к тексту поля ввода строку (смайлик, упоминание). */
    void appendToInput(String id, String text) {
        EditText et = inputs.get(id);
        if (et == null || text == null) {
            return;
        }
        int start = Math.max(0, et.getSelectionStart());
        if (start < 0 || start > et.getText().length()) {
            start = et.getText().length();
        }
        et.getText().insert(start, text);
    }

    void clearInput(String id) {
        EditText et = inputs.get(id);
        if (et != null) {
            et.setText("");
        }
    }

    void render(ScrollView scroll, JSONObject page) {
        LinearLayout root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = Ui.dp(ctx, 12);
        root.setPadding(pad, Ui.dp(ctx, 6), pad, Ui.dp(ctx, 24));
        root.setBackgroundColor(Ui.BG);
        renderBlocks(root, page.optJSONArray("blocks"));
        scroll.removeAllViews();
        scroll.addView(root, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        scroll.scrollTo(0, 0);
    }

    private void renderBlocks(LinearLayout root, JSONArray blocks) {
        if (blocks == null) {
            return;
        }
        LinearLayout current = root;
        ArrayList<LinearLayout> stack = new ArrayList<LinearLayout>();
        for (int i = 0; i < blocks.length(); i++) {
            JSONObject b = blocks.optJSONObject(i);
            if (b == null) {
                continue;
            }
            String k = b.optString("k", "");
            if ("begin".equals(k)) {
                LinearLayout card = new LinearLayout(ctx);
                card.setOrientation(LinearLayout.VERTICAL);
                int bg = Ui.parseColor(b.optString("bg", "#111920"), Ui.SURFACE);
                int bd = Ui.parseColor(b.optString("bd", "#263747"), Ui.LINE);
                Integer acc = b.has("ac") ? Ui.parseColor(b.optString("ac"), Ui.BLUE) : null;
                float r = (float) b.optDouble("r", 3);
                int p = Ui.dp(ctx, (float) b.optDouble("pad", 12));
                card.setBackgroundDrawable(Ui.card(bg, bd, acc, r, ctx));
                card.setPadding(p + (acc != null ? Ui.dp(ctx, 3) : 0), p, p, p);
                LinearLayout.LayoutParams lp = Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 4), Ui.dp(ctx, 8));
                current.addView(card, lp);
                stack.add(current);
                current = card;
            } else if ("end".equals(k)) {
                if (!stack.isEmpty()) {
                    current = stack.remove(stack.size() - 1);
                }
            } else if ("sp".equals(k)) {
                View v = new View(ctx);
                int h = Ui.dp(ctx, (float) b.optDouble("h", 8));
                current.addView(v, new LinearLayout.LayoutParams(1, h));
            } else if ("sep".equals(k)) {
                View v = Ui.divider(ctx);
                int mt = Ui.dp(ctx, (float) b.optDouble("mt", 10));
                int mb = Ui.dp(ctx, (float) b.optDouble("mb", 10));
                current.addView(v, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(ctx, 1), mt, mb));
            } else if ("tabs".equals(k)) {
                renderTabs(current, b.optJSONArray("items"));
            } else if ("p".equals(k)) {
                renderParagraph(current, b);
            }
        }
    }

    private void renderTabs(LinearLayout parent, JSONArray items) {
        if (items == null || items.length() == 0) {
            return;
        }
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(0, Ui.dp(ctx, 4), 0, Ui.dp(ctx, 4));
        for (int i = 0; i < items.length(); i++) {
            final JSONObject item = items.optJSONObject(i);
            if (item == null) {
                continue;
            }
            boolean on = item.optInt("on", 0) == 1;
            TextView tab = new TextView(ctx);
            tab.setText(item.optString("t", "").toUpperCase());
            tab.setTextSize(12f);
            tab.setTypeface(medium);
            tab.setSingleLine(true);
            tab.setGravity(Gravity.CENTER);
            tab.setPadding(Ui.dp(ctx, 14), Ui.dp(ctx, 9), Ui.dp(ctx, 14), Ui.dp(ctx, 9));
            if (on) {
                tab.setTextColor(Ui.INK);
                tab.setBackgroundDrawable(Ui.rounded(Ui.BLUE, 0, 2, ctx));
            } else {
                tab.setTextColor(0xff9fb3c4);
                tab.setBackgroundDrawable(Ui.rounded(0xff101821, 0xff253646, 2, ctx));
            }
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.rightMargin = Ui.dp(ctx, 6);
            tab.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    JSONObject act = item.optJSONObject("act");
                    if (act != null) {
                        host.onAction(act);
                    }
                }
            });
            row.addView(tab, lp);
        }
        parent.addView(row, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 4)));
    }

    private void renderParagraph(LinearLayout parent, JSONObject b) {
        JSONArray spans = b.optJSONArray("spans");
        if (spans == null || spans.length() == 0) {
            return;
        }
        float defSize = (float) b.optDouble("sz", 14.0);
        int defColor = Ui.parseColor(b.optString("c", "#e8eef4"), Ui.TEXT);
        String align = b.optString("align", "");
        boolean hasSpecial = false;
        for (int i = 0; i < spans.length(); i++) {
            JSONObject sp = spans.optJSONObject(i);
            if (sp != null && (sp.has("in") || sp.has("btn") || sp.has("img") || sp.has("chk"))) {
                hasSpecial = true;
                break;
            }
        }
        int mt = Ui.dp(ctx, (float) b.optDouble("mt", 4));
        int mb = Ui.dp(ctx, (float) b.optDouble("mb", 4));

        View content;
        if (!hasSpecial) {
            SpannableStringBuilder sb = new SpannableStringBuilder();
            appendSpans(sb, spans, defSize, defColor);
            if (sb.length() == 0) {
                return;
            }
            TextView tv = makeTextView(sb, defSize, defColor, align);
            content = tv;
        } else {
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            SpannableStringBuilder pending = new SpannableStringBuilder();
            for (int i = 0; i < spans.length(); i++) {
                JSONObject sp = spans.optJSONObject(i);
                if (sp == null) {
                    continue;
                }
                if (sp.has("in")) {
                    pending = flushText(row, pending, defSize, defColor, align);
                    row.addView(makeInput(sp), inputLayout(sp));
                } else if (sp.has("btn")) {
                    pending = flushText(row, pending, defSize, defColor, align);
                    row.addView(makeButton(sp), buttonLayout());
                } else if (sp.has("img")) {
                    pending = flushText(row, pending, defSize, defColor, align);
                    row.addView(makeImage(sp));
                } else if (sp.has("chk")) {
                    pending = flushText(row, pending, defSize, defColor, align);
                    CheckBox cb = new CheckBox(ctx);
                    cb.setChecked(sp.optInt("on", 0) == 1);
                    cb.setTextColor(Ui.TEXT);
                    row.addView(cb);
                } else if (sp.has("br")) {
                    pending.append("\n");
                } else {
                    appendOneSpan(pending, sp, defSize, defColor);
                }
            }
            flushText(row, pending, defSize, defColor, align);
            content = row;
        }

        // Оформленная карточка-абзац (заголовки секций, page-title и т.п.).
        if (b.has("bg") || b.has("ac")) {
            LinearLayout wrap = new LinearLayout(ctx);
            wrap.setOrientation(LinearLayout.VERTICAL);
            int bg = Ui.parseColor(b.optString("bg", "#16202b"), Ui.SURFACE_2);
            int bd = b.has("bd") ? Ui.parseColor(b.optString("bd", "#263747"), Ui.LINE) : Ui.LINE;
            Integer acc = b.has("ac") ? Ui.parseColor(b.optString("ac"), Ui.BLUE) : null;
            float r = (float) b.optDouble("r", 3);
            int p = Ui.dp(ctx, (float) b.optDouble("pad", 10));
            wrap.setBackgroundDrawable(Ui.card(bg, bd, acc, r, ctx));
            wrap.setPadding(p + (acc != null ? Ui.dp(ctx, 3) : 0), p, p, p);
            if (content.getLayoutParams() == null) {
                content.setLayoutParams(new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            } else {
                content.setLayoutParams(new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            }
            wrap.addView(content);
            parent.addView(wrap, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, mt, mb));
        } else {
            parent.addView(content, Ui.lp(hasSpecial ? ViewGroup.LayoutParams.MATCH_PARENT : ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT, mt, mb));
        }
    }

    private LinearLayout.LayoutParams inputLayout(JSONObject sp) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        lp.rightMargin = Ui.dp(ctx, 4);
        return lp;
    }

    private LinearLayout.LayoutParams buttonLayout() {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.leftMargin = Ui.dp(ctx, 4);
        return lp;
    }

    /** Выводит накопленный текст как TextView и возвращает новый пустой буфер. */
    private SpannableStringBuilder flushText(LinearLayout row, SpannableStringBuilder pending, float defSize, int defColor, String align) {
        if (pending.length() == 0) {
            return pending;
        }
        TextView tv = makeTextView(pending, defSize, defColor, align);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.rightMargin = Ui.dp(ctx, 4);
        row.addView(tv, lp);
        return new SpannableStringBuilder();
    }

    private TextView makeTextView(SpannableStringBuilder sb, float size, int color, String align) {
        TextView tv = new TextView(ctx);
        tv.setText(sb);
        tv.setTextSize(size);
        tv.setTextColor(color);
        tv.setTypeface(regular);
        tv.setLineSpacing(Ui.dp(ctx, 2), 1.05f);
        tv.setMovementMethod(LinkMovementMethod.getInstance());
        tv.setHighlightColor(0x3333b5e5);
        if ("center".equals(align)) {
            tv.setGravity(Gravity.CENTER_HORIZONTAL);
        } else if ("right".equals(align)) {
            tv.setGravity(Gravity.RIGHT);
        }
        tv.setLinkTextColor(Ui.BLUE_LIGHT);
        return tv;
    }

    private void appendSpans(SpannableStringBuilder sb, JSONArray spans, float defSize, int defColor) {
        for (int i = 0; i < spans.length(); i++) {
            JSONObject sp = spans.optJSONObject(i);
            if (sp == null) {
                continue;
            }
            if (sp.has("br")) {
                sb.append("\n");
            } else {
                appendOneSpan(sb, sp, defSize, defColor);
            }
        }
    }

    private void appendOneSpan(SpannableStringBuilder sb, JSONObject sp, float defSize, int defColor) {
        if (!sp.has("t")) {
            if (sp.has("img")) {
                // В текстовом потоке картинку заменяем пробелом (обычно img в отдельных спанах).
                sb.append(" ");
            }
            return;
        }
        String text = sp.optString("t", "");
        if (text.length() == 0) {
            return;
        }
        int start = sb.length();
        sb.append(text);
        int end = sb.length();
        int color = Ui.parseColor(sp.optString("c", ""), 0);
        if (sp.has("c")) {
            sb.setSpan(new ForegroundColorSpan(color), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        float size = (float) sp.optDouble("sz", defSize);
        if (Math.abs(size - defSize) > 0.1) {
            sb.setSpan(new AbsoluteSizeSpan(Math.round(size), true), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        if (sp.optInt("b", 0) == 1) {
            sb.setSpan(new StyleSpan(Typeface.BOLD), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        if (sp.optInt("i", 0) == 1) {
            sb.setSpan(new StyleSpan(Typeface.ITALIC), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        if (sp.optInt("u", 0) == 1) {
            sb.setSpan(new UnderlineSpan(), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        final JSONObject act = sp.optJSONObject("act");
        if (act != null) {
            sb.setSpan(new ClickableSpan() {
                @Override
                public void onClick(View widget) {
                    host.onAction(act);
                }

                @Override
                public void updateDrawState(android.text.TextPaint ds) {
                    super.updateDrawState(ds);
                    ds.setUnderlineText(true);
                }
            }, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
    }

    private EditText makeInput(final JSONObject sp) {
        final String id = sp.optString("in", "input");
        EditText et = new EditText(ctx);
        et.setSingleLine(true);
        et.setTextSize(14f);
        et.setTypeface(regular);
        et.setTextColor(0xffffffff);
        et.setHintTextColor(0xff748595);
        et.setText(sp.optString("v", ""));
        et.setHint(sp.optString("ph", ""));
        boolean pw = sp.optInt("pw", 0) == 1;
        if (pw) {
            et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        } else {
            et.setInputType(InputType.TYPE_CLASS_TEXT);
        }
        et.setImeOptions(EditorInfo.IME_ACTION_DONE);
        et.setBackgroundResource(R.drawable.bg_input);
        int hp = Ui.dp(ctx, 10);
        int vp = Ui.dp(ctx, 9);
        et.setPadding(hp, vp, hp, vp);
        et.setTag(id);
        inputs.put(id, et);
        et.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {
            }

            public void onTextChanged(CharSequence s, int start, int before, int count) {
            }

            public void afterTextChanged(Editable s) {
                host.onInputChanged(id, s.toString());
            }
        });
        return et;
    }

    private Button makeButton(JSONObject sp) {
        final JSONObject spRef = sp;
        Button b = Ui.primaryButton(ctx, sp.optString("btn", "OK"), medium);
        b.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                JSONObject act = spRef.optJSONObject("act");
                if (act == null) {
                    act = new JSONObject();
                    try {
                        if (spRef.has("submit")) {
                            act.put("submit", spRef.optString("submit"));
                        } else if (spRef.has("onclick")) {
                            act.put("onclick", spRef.optString("onclick"));
                        }
                    } catch (Throwable ignored) {
                    }
                }
                host.onAction(act);
            }
        });
        return b;
    }

    private ImageView makeImage(final JSONObject sp) {
        ImageView iv = new ImageView(ctx);
        int w = Ui.dp(ctx, (float) sp.optDouble("w", 44));
        int h = Ui.dp(ctx, (float) sp.optDouble("h", 44));
        if (w <= 0) {
            w = Ui.dp(ctx, 44);
        }
        if (h <= 0) {
            h = Ui.dp(ctx, 44);
        }
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(w, h);
        lp.rightMargin = Ui.dp(ctx, 8);
        iv.setLayoutParams(lp);
        iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
        iv.setBackgroundDrawable(Ui.rounded(0xff0b131a, 0xff2c4052, 3, ctx));
        String src = sp.optString("img", "");
        String abs = src;
        if (src.startsWith("/") && !src.startsWith("//")) {
            abs = host.origin() + src;
        } else if (src.startsWith("//")) {
            abs = "https:" + src;
        } else if (!src.startsWith("http://") && !src.startsWith("https://") && src.length() > 0) {
            abs = host.origin() + "/" + src;
        }
        ImageLoader.get().load(abs, iv);
        final JSONObject act = sp.optJSONObject("act");
        if (act != null) {
            iv.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    host.onAction(act);
                }
            });
        }
        return iv;
    }
}

package su.ynd.soap;

import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.text.InputFilter;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;

/**
 * Нативный экран чата Soap без WebView: список сообщений, поле ввода,
 * комнаты, смайлы, ник и аккаунт. Данные получает из Rust-ядра
 * (nativeChatLoad/nativeChatSend/nativeChatSetNick/nativeChatLogout),
 * опрашивает новые сообщения раз в 2,5 секунды.
 */
final class ChatScreen {
    interface Host {
        String origin();

        void toast(String message);
    }

    private static final String[] SMILES = {"🙂", "😄", "😉", "😍", "😢", "😡", "😎", "👍", "👎", "❤️", "🔥", "🎉"};
    private static final int[] NICK_COLORS = {
            0xff66d3f0, 0xffff6b6b, 0xff99cc00, 0xffd18cff, 0xffffb74d, 0xff4dd0e1,
            0xffff8fa3, 0xff8c9eff, 0xffffd54f, 0xff80cbc4
    };

    private final Context ctx;
    private final Host host;
    private final Typeface regular;
    private final Typeface medium;
    private final Typeface bold;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private LinearLayout container;
    private ScrollView scroll;
    private LinearLayout root;
    private LinearLayout messagesBox;
    private TextView titleView;
    private TextView statusView;
    private TextView usersView;
    private TextView accountView;
    private TextView onlineView;
    private LinearLayout roomsRow;
    private EditText composer;
    private Button sendButton;
    private EditText nickInput;
    private Button nickButton;
    private Button loginButton;
    private Button logoutButton;

    private String room = "general";
    private String roomTitle = "Общий";
    private String nick = "";
    private String meNick = "";
    private String meEmail = "";
    private final List<JSONObject> messages = new ArrayList<JSONObject>();
    private final HashSet<Long> seenIds = new HashSet<Long>();
    private long lastId = 0;
    private boolean active = false;
    private boolean loading = false;
    private boolean polling = false;
    private boolean sending = false;
    private boolean wasNearBottom = true;
    private int requestSeq = 0;
    private boolean smilesVisible = false;
    private boolean accountButtonShown = false;

    ChatScreen(Context ctx, Host host, Typeface regular, Typeface medium, Typeface bold) {
        this.ctx = ctx;
        this.host = host;
        this.regular = regular;
        this.medium = medium;
        this.bold = bold;
    }

    // ------------------------------------------------------------------

    /** ?????????? ??? ?????? ??????????? ?????????? (MainActivity). */
    void openIn(LinearLayout container, String room) {
        this.container = container;
        this.scroll = new ScrollView(ctx);
        this.scroll.setBackgroundColor(Ui.BG);
        container.removeAllViews();
        container.addView(this.scroll, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        this.room = sanitizeRoom(room);
        this.messages.clear();
        this.seenIds.clear();
        this.lastId = 0;
        buildUi();
        active = true;
        handler.removeCallbacks(pollTask);
        load(true);
    }

    void resume() {
        if (active) {
            schedulePoll(0);
        }
    }

    void pause() {
        handler.removeCallbacks(pollTask);
    }

    void destroy() {
        active = false;
        handler.removeCallbacks(pollTask);
    }

    boolean isActive() {
        return active;
    }

    String currentRoom() {
        return room;
    }

    private static String sanitizeRoom(String r) {
        if (r == null) {
            return "general";
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < r.length(); i++) {
            char c = r.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-') {
                sb.append(c);
            }
        }
        String out = sb.toString();
        return out.length() == 0 ? "general" : out;
    }

    // ------------------------------------------------------------------
    // Построение интерфейса
    // ------------------------------------------------------------------

    private TextView label(String text, float size, int color, Typeface tf) {
        TextView tv = new TextView(ctx);
        tv.setText(text);
        tv.setTextSize(size);
        tv.setTextColor(color);
        if (tf != null) {
            tv.setTypeface(tf);
        }
        return tv;
    }

    private LinearLayout card() {
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackgroundDrawable(Ui.card(Ui.SURFACE, Ui.LINE, Ui.BLUE, 3, ctx));
        int p = Ui.dp(ctx, 12);
        box.setPadding(p + Ui.dp(ctx, 3), p, p, p);
        return box;
    }

    private void buildUi() {
        root = new LinearLayout(ctx);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = Ui.dp(ctx, 12);
        root.setPadding(pad, Ui.dp(ctx, 8), pad, Ui.dp(ctx, 24));
        root.setBackgroundColor(Ui.BG);

        // Заголовок чата и счётчик онлайна.
        LinearLayout head = new LinearLayout(ctx);
        head.setOrientation(LinearLayout.HORIZONTAL);
        head.setGravity(Gravity.CENTER_VERTICAL);
        titleView = label("Чат@soap — " + roomTitle, 16f, 0xffffffff, bold);
        titleView.setSingleLine(true);
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        head.addView(titleView, tlp);
        onlineView = label("в сети: 0", 12f, Ui.BLUE_LIGHT, medium);
        head.addView(onlineView);
        root.addView(head, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 2), Ui.dp(ctx, 8)));

        // Карточка сообщений.
        LinearLayout msgCard = card();
        messagesBox = new LinearLayout(ctx);
        messagesBox.setOrientation(LinearLayout.VERTICAL);
        msgCard.addView(messagesBox, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        root.addView(msgCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        // Поле ввода и кнопки.
        LinearLayout composeCard = card();
        LinearLayout composeRow = new LinearLayout(ctx);
        composeRow.setOrientation(LinearLayout.HORIZONTAL);
        composeRow.setGravity(Gravity.CENTER_VERTICAL);
        composer = new EditText(ctx);
        composer.setSingleLine(true);
        composer.setTextSize(14f);
        composer.setTypeface(regular);
        composer.setTextColor(0xffffffff);
        composer.setHintTextColor(0xff748595);
        composer.setHint("Введите сообщение…");
        composer.setInputType(InputType.TYPE_CLASS_TEXT);
        composer.setImeOptions(EditorInfo.IME_ACTION_SEND);
        composer.setFilters(new InputFilter[]{new InputFilter.LengthFilter(400)});
        composer.setBackgroundResource(R.drawable.bg_input);
        int hp = Ui.dp(ctx, 10);
        int vp = Ui.dp(ctx, 9);
        composer.setPadding(hp, vp, hp, vp);
        composer.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            public boolean onEditorAction(TextView v, int actionId, android.view.KeyEvent event) {
                if (actionId == EditorInfo.IME_ACTION_SEND) {
                    send();
                    return true;
                }
                return false;
            }
        });
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        clp.rightMargin = Ui.dp(ctx, 6);
        composeRow.addView(composer, clp);
        sendButton = Ui.primaryButton(ctx, "Отправить", medium);
        sendButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                send();
            }
        });
        composeRow.addView(sendButton);
        composeCard.addView(composeRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        LinearLayout toolsRow = new LinearLayout(ctx);
        toolsRow.setOrientation(LinearLayout.HORIZONTAL);
        Button smileBtn = Ui.ghostButton(ctx, "Смайлы", medium);
        smileBtn.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                showSmiles(!smilesVisible);
            }
        });
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        blp.rightMargin = Ui.dp(ctx, 6);
        blp.topMargin = Ui.dp(ctx, 8);
        toolsRow.addView(smileBtn, blp);
        Button refreshBtn = Ui.ghostButton(ctx, "Обновить", medium);
        refreshBtn.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                load(false);
            }
        });
        LinearLayout.LayoutParams blp2 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        blp2.topMargin = Ui.dp(ctx, 8);
        toolsRow.addView(refreshBtn, blp2);
        composeCard.addView(toolsRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        LinearLayout smilesRow = new LinearLayout(ctx);
        smilesRow.setOrientation(LinearLayout.HORIZONTAL);
        smilesRow.setTag("smilesRow");
        for (final String sm : SMILES) {
            Button sb = new Button(ctx);
            sb.setText(sm);
            sb.setTextSize(18f);
            sb.setPadding(0, 0, 0, 0);
            sb.setMinWidth(0);
            sb.setMinimumWidth(0);
            sb.setMinHeight(0);
            sb.setMinimumHeight(0);
            sb.setBackgroundDrawable(Ui.rounded(0xff0e161d, 0xff2a3c4c, 2, ctx));
            sb.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    insertText(sm);
                }
            });
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, Ui.dp(ctx, 38), 1f);
            slp.leftMargin = Ui.dp(ctx, 2);
            slp.rightMargin = Ui.dp(ctx, 2);
            slp.topMargin = Ui.dp(ctx, 6);
            smilesRow.addView(sb, slp);
        }
        smilesRow.setVisibility(View.GONE);
        composeCard.addView(smilesRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        statusView = label("", 12.5f, 0xffff5252, regular);
        statusView.setVisibility(View.GONE);
        composeCard.addView(statusView, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 6), 0));

        root.addView(composeCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        // Комнаты.
        LinearLayout roomsCard = card();
        roomsCard.addView(label("КОМНАТЫ", 12f, Ui.ORANGE_LIGHT, bold));
        roomsRow = new LinearLayout(ctx);
        roomsRow.setOrientation(LinearLayout.HORIZONTAL);
        roomsRow.setPadding(0, Ui.dp(ctx, 8), 0, 0);
        roomsCard.addView(roomsRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        root.addView(roomsCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        // В сети.
        LinearLayout usersCard = card();
        usersCard.addView(label("В СЕТИ", 12f, Ui.ORANGE_LIGHT, bold));
        usersView = label("…", 13f, Ui.TEXT_2, regular);
        usersCard.addView(usersView, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 6), 0));
        root.addView(usersCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        // Ник и аккаунт.
        LinearLayout nickCard = card();
        nickCard.addView(label("ВАШ НИК", 12f, Ui.ORANGE_LIGHT, bold));
        LinearLayout nickRow = new LinearLayout(ctx);
        nickRow.setOrientation(LinearLayout.HORIZONTAL);
        nickRow.setGravity(Gravity.CENTER_VERTICAL);
        nickInput = new EditText(ctx);
        nickInput.setSingleLine(true);
        nickInput.setTextSize(14f);
        nickInput.setTypeface(regular);
        nickInput.setTextColor(0xffffffff);
        nickInput.setHintTextColor(0xff748595);
        nickInput.setHint("Ник (2–20 символов)");
        nickInput.setInputType(InputType.TYPE_CLASS_TEXT);
        nickInput.setFilters(new InputFilter[]{new InputFilter.LengthFilter(20)});
        nickInput.setBackgroundResource(R.drawable.bg_input);
        nickInput.setPadding(hp, vp, hp, vp);
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        nlp.rightMargin = Ui.dp(ctx, 6);
        nlp.topMargin = Ui.dp(ctx, 8);
        nickRow.addView(nickInput, nlp);
        nickButton = Ui.primaryButton(ctx, "OK", medium);
        LinearLayout.LayoutParams nblp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        nblp.topMargin = Ui.dp(ctx, 8);
        nickRow.addView(nickButton, nblp);
        nickButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                applyNick();
            }
        });
        nickCard.addView(nickRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        TextView nickHint = label("2–20 символов: буквы, цифры, пробел, _ . -", 12f, Ui.MUTED, regular);
        nickCard.addView(nickHint, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 6), 0));
        root.addView(nickCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        LinearLayout accCard = card();
        accCard.addView(label("АККАУНТ@SOAP", 12f, Ui.ORANGE_LIGHT, bold));
        accountView = label("Гость. Войдите в аккаунт, чтобы занять ник.", 13f, Ui.TEXT_2, regular);
        accCard.addView(accountView, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Ui.dp(ctx, 6), 0));
        LinearLayout accRow = new LinearLayout(ctx);
        accRow.setOrientation(LinearLayout.HORIZONTAL);
        loginButton = Ui.primaryButton(ctx, "Войти", medium);
        logoutButton = Ui.ghostButton(ctx, "Выйти", medium);
        loginButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                loadRoom("login");
            }
        });
        logoutButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                doLogout();
            }
        });
        LinearLayout.LayoutParams alp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        alp.rightMargin = Ui.dp(ctx, 6);
        alp.topMargin = Ui.dp(ctx, 8);
        accRow.addView(loginButton, alp);
        LinearLayout.LayoutParams alp2 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        alp2.topMargin = Ui.dp(ctx, 8);
        accRow.addView(logoutButton, alp2);
        accCard.addView(accRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        root.addView(accCard, Ui.lp(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 0, Ui.dp(ctx, 8)));

        scroll.removeAllViews();
        scroll.addView(root, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        scroll.scrollTo(0, 0);
        renderRooms(null);
        updateUserInfo();
        updateEmptyState("Загрузка…");
    }

    private void updateEmptyState(String text) {
        if (messagesBox.getChildCount() == 0) {
            TextView tv = label(text, 13f, Ui.MUTED, regular);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(0, Ui.dp(ctx, 14), 0, Ui.dp(ctx, 14));
            tv.setTag("empty");
            messagesBox.addView(tv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }
    }

    private void clearEmptyState() {
        View first = messagesBox.getChildAt(0);
        if (first != null && "empty".equals(first.getTag())) {
            messagesBox.removeViewAt(0);
        }
    }

    // ------------------------------------------------------------------
    // Сеть
    // ------------------------------------------------------------------

    private void load(boolean initial) {
        if (loading) {
            return;
        }
        loading = true;
        final int seq = ++requestSeq;
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    json = MainActivity.nativeChatLoad(room);
                } catch (Throwable t) {
                    json = "{\"ok\":false,\"error\":\"Ошибка ядра: " + t + "\"}";
                }
                final String result = json;
                handler.post(new Runnable() {
                    public void run() {
                        loading = false;
                        if (!active || seq != requestSeq) {
                            return;
                        }
                        applyLoad(result);
                    }
                });
            }
        }, "soap-chat-load").start();
    }

    private void applyLoad(String json) {
        JSONObject r;
        try {
            r = new JSONObject(json);
        } catch (Throwable t) {
            setStatus("Ошибка ответа чата");
            schedulePoll(3000);
            return;
        }
        if (!r.optBoolean("ok", false)) {
            String err = r.optString("error", "Нет связи с чатом");
            setStatus(err);
            if (messagesBox.getChildCount() == 0) {
                clearEmptyState();
                updateEmptyState("Нет связи с чатом");
            }
            schedulePoll(3000);
            return;
        }
        clearEmptyState();
        setStatus("");
        String newRoom = r.optString("room", room);
        if (!newRoom.equals(room)) {
            room = newRoom;
        }
        roomTitle = r.optString("roomTitle", roomTitle);
        titleView.setText("Чат@soap — " + roomTitle);
        int online = r.optInt("online", 0);
        onlineView.setText("в сети: " + online);
        nick = r.optString("nick", nick);
        if (!nick.equals(nickInput.getText().toString()) && nickInput.getText().length() == 0) {
            nickInput.setText(nick);
        }
        JSONObject me = r.optJSONObject("me");
        meNick = me == null ? "" : me.optString("nick", "");
        meEmail = me == null ? "" : me.optString("email", "");
        boolean tokenRejected = r.optBoolean("authOk", true) == false && meNick.length() == 0 && r.has("authOk") && !r.isNull("authOk");
        long last = r.optLong("lastId", 0);
        if (last > lastId) {
            lastId = last;
        }
        boolean hadMessages = !messages.isEmpty();
        JSONArray arr = r.optJSONArray("messages");
        boolean added = false;
        if (arr != null) {
            for (int i = 0; i < arr.length(); i++) {
                JSONObject m = arr.optJSONObject(i);
                if (m == null) {
                    continue;
                }
                long id = m.optLong("id", 0);
                if (id > 0 && seenIds.contains(id)) {
                    continue;
                }
                if (id > 0) {
                    seenIds.add(id);
                }
                messages.add(m);
                added = true;
            }
        }
        JSONArray deleted = r.optJSONArray("deleted");
        if (deleted != null && deleted.length() > 0) {
            for (int i = 0; i < deleted.length(); i++) {
                long id = deleted.optLong(i, 0);
                for (int j = messages.size() - 1; j >= 0; j--) {
                    if (messages.get(j).optLong("id", 0) == id) {
                        messages.remove(j);
                    }
                }
            }
            added = true;
            rebuildMessages();
        } else if (added || !hadMessages) {
            if (hadMessages && wasNearBottom) {
                // Дорисовываем только новые сообщения.
                int start = messagesBox.getChildCount();
                appendMessagesFrom(start);
            } else {
                rebuildMessages();
            }
        }
        JSONArray roomsArr = r.optJSONArray("rooms");
        renderRooms(roomsArr);
        renderUsers(r.optJSONArray("users"));
        if (tokenRejected) {
            setStatus("Вход в чат устарел. Войдите снова или смените ник на свободный.");
        }
        if (added && hadMessages && wasNearBottom) {
            scroll.post(new Runnable() {
                public void run() {
                    scroll.fullScroll(View.FOCUS_DOWN);
                }
            });
        }
        updateUserInfo();
        schedulePoll(2500);
    }

    private void schedulePoll(long delay) {
        handler.removeCallbacks(pollTask);
        if (active) {
            handler.postDelayed(pollTask, delay);
        }
    }

    private final Runnable pollTask = new Runnable() {
        public void run() {
            if (active && !loading) {
                load(false);
            }
        }
    };

    private void setStatus(String text) {
        if (text == null || text.length() == 0) {
            statusView.setVisibility(View.GONE);
        } else {
            statusView.setText(text);
            statusView.setVisibility(View.VISIBLE);
        }
    }

    private void send() {
        final String text = composer.getText().toString().trim();
        if (text.length() == 0) {
            setStatus("Введите сообщение");
            return;
        }
        if (sending) {
            return;
        }
        sending = true;
        sendButton.setEnabled(false);
        setStatus("");
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    json = MainActivity.nativeChatSend(text);
                } catch (Throwable t) {
                    json = "{\"ok\":false,\"error\":\"Ошибка ядра: " + t + "\"}";
                }
                final String result = json;
                handler.post(new Runnable() {
                    public void run() {
                        sending = false;
                        sendButton.setEnabled(true);
                        JSONObject r;
                        try {
                            r = new JSONObject(result);
                        } catch (Throwable t) {
                            r = new JSONObject();
                        }
                        if (r.optBoolean("ok", false)) {
                            composer.setText("");
                            JSONObject msg = r.optJSONObject("message");
                            if (msg != null) {
                                long id = msg.optLong("id", 0);
                                if (id == 0 || !seenIds.contains(id)) {
                                    if (id > 0) {
                                        seenIds.add(id);
                                    }
                                    messages.add(msg);
                                    appendMessagesFrom(messagesBox.getChildCount());
                                    if (id > lastId) {
                                        lastId = id;
                                    }
                                    scroll.post(new Runnable() {
                                        public void run() {
                                            scroll.fullScroll(View.FOCUS_DOWN);
                                        }
                                    });
                                }
                            }
                        } else {
                            setStatus(r.optString("error", "Не удалось отправить сообщение"));
                        }
                    }
                });
            }
        }, "soap-chat-send").start();
    }

    private void applyNick() {
        final String value = nickInput.getText().toString().trim();
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    json = MainActivity.nativeChatSetNick(value);
                } catch (Throwable t) {
                    json = "{\"ok\":false,\"error\":\"Ошибка ядра: " + t + "\"}";
                }
                final String result = json;
                handler.post(new Runnable() {
                    public void run() {
                        JSONObject r;
                        try {
                            r = new JSONObject(result);
                        } catch (Throwable t) {
                            r = new JSONObject();
                        }
                        if (r.optBoolean("ok", false)) {
                            nick = r.optString("nick", value);
                            setStatus("");
                            host.toast("Ник: " + nick);
                            load(false);
                        } else {
                            setStatus(r.optString("error", "Некорректный ник"));
                        }
                    }
                });
            }
        }, "soap-chat-nick").start();
    }

    private void doLogout() {
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    json = MainActivity.nativeChatLogout();
                } catch (Throwable t) {
                    json = "{\"ok\":true}";
                }
                final String result = json;
                handler.post(new Runnable() {
                    public void run() {
                        meNick = "";
                        meEmail = "";
                        try {
                            JSONObject r = new JSONObject(result);
                            if (r.has("toast")) {
                                host.toast(r.optString("toast"));
                            }
                        } catch (Throwable ignored) {
                        }
                        updateUserInfo();
                        load(false);
                    }
                });
            }
        }, "soap-chat-logout").start();
    }

    private void loadRoom(String r) {
        if ("login".equals(r)) {
            // Экран входа открывает MainActivity (нативная страница login.html).
            hostRequestLogin();
            return;
        }
        room = r;
        messages.clear();
        seenIds.clear();
        lastId = 0;
        messagesBox.removeAllViews();
        titleView.setText("Чат@soap — " + r);
        updateEmptyState("Загрузка…");
        load(true);
    }

    private void hostRequestLogin() {
        // Через действие ядра: chat_login откроет нативный экран входа.
        try {
            JSONObject act = new JSONObject();
            act.put("op", "chat_login");
            JSONObject r = new JSONObject(MainActivity.nativeAction(act.toString(), "{}", "{}"));
            if (r.optBoolean("openLogin", false) || r.has("openLogin")) {
                // MainActivity слушает это через onAction-мост: используем callback хоста.
                if (host instanceof MainActivity) {
                    ((MainActivity) host).openLoginScreen("login");
                }
                return;
            }
        } catch (Throwable ignored) {
        }
        if (host instanceof MainActivity) {
            ((MainActivity) host).openLoginScreen("login");
        }
    }

    // ------------------------------------------------------------------
    // Отрисовка сообщений, комнат, пользователей
    // ------------------------------------------------------------------

    private void rebuildMessages() {
        messagesBox.removeAllViews();
        appendMessagesFrom(0);
        if (messages.isEmpty()) {
            updateEmptyState("Сообщений пока нет. Напишите первым!");
        }
    }

    private void appendMessagesFrom(int startIndex) {
        int total = messages.size();
        for (int i = startIndex; i < total; i++) {
            JSONObject m = messages.get(i);
            boolean sys = m.optBoolean("sys", false);
            String time = m.optString("time", "");
            String nickM = m.optString("nick", "");
            String text = m.optString("text", "");
            SpannableStringBuilder sb = new SpannableStringBuilder();
            if (sys) {
                sb.append(text);
                int c = text.length();
                if (c > 0) {
                    sb.setSpan(new ForegroundColorSpan(Ui.MUTED), 0, c, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
                }
                TextView tv = new TextView(ctx);
                tv.setText(sb);
                tv.setTextSize(12.5f);
                tv.setTypeface(regular);
                tv.setGravity(Gravity.CENTER);
                tv.setPadding(0, Ui.dp(ctx, 4), 0, Ui.dp(ctx, 4));
                messagesBox.addView(tv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                continue;
            }
            int start = sb.length();
            sb.append(time);
            sb.append("  ");
            int timeEnd = sb.length();
            sb.setSpan(new ForegroundColorSpan(0xff7f93a5), start, timeEnd, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            int nStart = sb.length();
            sb.append(nickM);
            int nEnd = sb.length();
            sb.setSpan(new ForegroundColorSpan(nickColor(nickM)), nStart, nEnd, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            sb.setSpan(new StyleSpan(Typeface.BOLD), nStart, nEnd, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            sb.append(": ");
            int tStart = sb.length();
            sb.append(text);
            int tEnd = sb.length();
            sb.setSpan(new ForegroundColorSpan(0xffd5e0e9), tStart, tEnd, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            TextView tv = new TextView(ctx);
            tv.setText(sb);
            tv.setTextSize(13.5f);
            tv.setTypeface(regular);
            tv.setLineSpacing(Ui.dp(ctx, 2), 1.05f);
            tv.setPadding(0, Ui.dp(ctx, 4), 0, Ui.dp(ctx, 4));
            messagesBox.addView(tv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }
    }

    private static int nickColor(String nick) {
        int h = 0;
        for (int i = 0; i < nick.length(); i++) {
            h = (h * 31 + nick.charAt(i)) & 0x7fffffff;
        }
        return NICK_COLORS[h % NICK_COLORS.length];
    }

    private void renderRooms(JSONArray roomsArr) {
        List<String[]> list = new ArrayList<String[]>();
        if (roomsArr != null && roomsArr.length() > 0) {
            for (int i = 0; i < roomsArr.length(); i++) {
                JSONObject r = roomsArr.optJSONObject(i);
                if (r == null) {
                    continue;
                }
                list.add(new String[]{r.optString("code", ""), r.optString("title", "")});
            }
        }
        if (list.isEmpty()) {
            list.add(new String[]{"general", "Общий"});
            list.add(new String[]{"dating", "Знакомства"});
            list.add(new String[]{"fluff", "Флудилка"});
            list.add(new String[]{"tech", "Технологии"});
        }
        roomsRow.removeAllViews();
        for (final String[] roomItem : list) {
            boolean on = roomItem[0].equals(room);
            Button b = new Button(ctx);
            b.setText(roomItem[1]);
            b.setTextSize(12f);
            b.setTypeface(medium);
            b.setSingleLine(true);
            b.setPadding(Ui.dp(ctx, 10), 0, Ui.dp(ctx, 10), 0);
            b.setMinWidth(0);
            b.setMinimumWidth(0);
            b.setMinHeight(0);
            b.setMinimumHeight(0);
            if (on) {
                b.setTextColor(Ui.INK);
                b.setBackgroundDrawable(Ui.rounded(Ui.BLUE, 0, 2, ctx));
            } else {
                b.setTextColor(0xff9fc7dd);
                b.setBackgroundDrawable(Ui.rounded(0xff0e161d, 0xff2a3c4c, 2, ctx));
            }
            b.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    if (!roomItem[0].equals(room)) {
                        loadRoom(roomItem[0]);
                    }
                }
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, Ui.dp(ctx, 36), 1f);
            lp.rightMargin = Ui.dp(ctx, 6);
            roomsRow.addView(b, lp);
        }
    }

    private void renderUsers(JSONArray usersArr) {
        if (usersArr == null || usersArr.length() == 0) {
            usersView.setText("Пока никого нет");
            return;
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < usersArr.length(); i++) {
            String u = usersArr.optString(i, "");
            if (u.length() == 0) {
                continue;
            }
            if (sb.length() > 0) {
                sb.append("  ·  ");
            }
            sb.append(u);
        }
        usersView.setText(sb.length() == 0 ? "Пока никого нет" : sb.toString());
    }

    private void updateUserInfo() {
        if (meNick.length() > 0) {
            accountView.setText("Вы вошли как " + meNick + (meEmail.length() > 0 ? " (" + meEmail + ")" : ""));
            accountView.setTextColor(Ui.GREEN);
            loginButton.setVisibility(View.GONE);
            logoutButton.setVisibility(View.VISIBLE);
            nickButton.setEnabled(false);
        } else {
            accountView.setText("Гость. Войдите в аккаунт, чтобы занять ник.");
            accountView.setTextColor(Ui.TEXT_2);
            loginButton.setVisibility(View.VISIBLE);
            logoutButton.setVisibility(View.GONE);
            nickButton.setEnabled(true);
        }
    }

    private void showSmiles(boolean show) {
        smilesVisible = show;
        View v = composer.getRootView().findViewWithTag("smilesRow");
        if (v != null) {
            v.setVisibility(show ? View.VISIBLE : View.GONE);
        }
    }

    private void insertText(String text) {
        int start = Math.max(0, composer.getSelectionStart());
        if (start < 0 || start > composer.getText().length()) {
            start = composer.getText().length();
        }
        composer.getText().insert(start, text);
    }

    /** Координата низа контента для проверки «прокручен ли чат вниз». */
    boolean nearBottom() {
        if (scroll == null) {
            return true;
        }
        View child = scroll.getChildAt(0);
        if (child == null) {
            return true;
        }
        int diff = child.getBottom() - (scroll.getScrollY() + scroll.getHeight());
        return diff < Ui.dp(ctx, 120);
    }
}

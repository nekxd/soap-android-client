package su.ynd.soap;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.UnsupportedEncodingException;
import java.net.URLEncoder;
import java.util.ArrayList;

/**
 * Soap 2.5 — нативный клиент soap.ynd.su (Android 2.3.3+), БЕЗ WebView.
 *
 * Интерфейс: Holo Dark шапка с логотипом @ и вкладками, экраны Главная /
 * Поиск / Чат / Софт, свёрстанные обычными Android-виджетами. Страницы сайта
 * ядро на Rust превращает в JSON-блоки (src/ui.rs), а BlockRenderer собирает
 * из них TextView/EditText/Button/ImageView. Весь сетевой стек (TLS 1.2/1.3,
 * HTTPS, загрузки, аккаунт, чат, поиск, софт, погода/курсы/новости) — в Rust.
 */
public class MainActivity extends Activity implements BlockRenderer.Host, ChatScreen.Host {
    private static final int ACTION_ZAPRET2 = 100;

    // JNI-функции из src/lib.rs и src/jni_ui.rs.
    static native int nativeStart(String filesDir);
    static native void nativeStop();
    static native int nativeSyncTab(String url);
    static native String nativeOnTabSelected(int index, String currentUrl);
    static native String nativeOnMenuAction(int action, String currentUrl, String pageTitle);
    static native boolean nativeIsHoloTheme();

    static native String nativeGetSettings();
    static native String nativeSetInstance(String url);
    static native String nativeSetSilentInstall(boolean enabled);
    static native String nativeLogin(String login, String password);
    static native String nativeLogout();

    static native long nativeStartDownload(String url, String destPath, String name, String referer);
    static native String nativeDownloadStatus(long id);
    static native void nativeCancelDownload(long id);
    static native void nativeReleaseDownload(long id);

    static native String nativeLoadUrl(String url);
    static native String nativeAction(String actionJson, String fieldsJson, String pageJson);
    static native String nativeChatLoad(String room);
    static native String nativeChatSend(String text);
    static native String nativeChatSetNick(String nick);
    static native String nativeChatLogout();
    static native String nativeSearch(String query, int page);
    static native String nativeSoft(String store, String cat, String q, int page);
    static native void nativeResetUi();
    static native String nativeUiInfo();
    static native byte[] nativeFont(int which);

    private static boolean sLibLoaded = false;
    private static String sLibError = null;

    static {
        try {
            System.loadLibrary("soap");
            sLibLoaded = true;
        } catch (Throwable t) {
            sLibError = t.toString();
        }
    }

    private ProgressBar progress;
    private TextView[] tabs;
    private ImageButton menuButton;
    private TextView subtitleView;
    private ImageView logoView;
    private View fatalView;
    private ScrollView contentScroll;
    private LinearLayout chatContainer;

    private String origin;
    private String currentUrl = "";
    private String pageTitle = "";
    private JSONObject currentPage;
    private boolean chatMode = false;
    private PopupWindow menuPopup;
    private int activeTab = -1;

    private SoapDownloads downloads;
    private SoapSettings settings;
    private BlockRenderer renderer;
    private ChatScreen chat;

    private final ArrayList<String> history = new ArrayList<String>();
    private String pendingCityOp = "";
    private final Handler ui = new Handler(Looper.getMainLooper());

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        progress = (ProgressBar) findViewById(R.id.progress);
        menuButton = (ImageButton) findViewById(R.id.btn_menu);
        subtitleView = (TextView) findViewById(R.id.subtitle);
        logoView = (ImageView) findViewById(R.id.logo);
        fatalView = findViewById(R.id.fatal);
        contentScroll = (ScrollView) findViewById(R.id.content);
        chatContainer = (LinearLayout) findViewById(R.id.chat_container);
        tabs = new TextView[]{
                (TextView) findViewById(R.id.tab_home),
                (TextView) findViewById(R.id.tab_search),
                (TextView) findViewById(R.id.tab_chat),
                (TextView) findViewById(R.id.tab_soft)
        };

        applyBranding();

        for (int i = 0; i < tabs.length; i++) {
            final int index = i;
            tabs[i].setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    onTabClicked(index);
                }
            });
        }
        menuButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                showMenu();
            }
        });

        if (!sLibLoaded) {
            showFatal("Не удалось загрузить ядро приложения (libsoap.so).\n\n" + sLibError);
            return;
        }

        downloads = new SoapDownloads(this);
        settings = new SoapSettings(this);
        chat = new ChatScreen(this, this, typefaceRegular(), typefaceMedium(), typefaceBold());

        int port;
        try {
            port = nativeStart(getFilesDir().getAbsolutePath());
        } catch (Throwable t) {
            showFatal("Ошибка запуска ядра приложения:\n" + t);
            return;
        }
        if (port <= 0) {
            showFatal("Не удалось запустить локальное ядро.\nПопробуйте перезапустить приложение.");
            return;
        }
        origin = "http://127.0.0.1:" + port;
        ImageLoader.get().setOrigin(origin);
        renderer = new BlockRenderer(this, this);

        updateHeader();
        String start = (savedInstanceState != null) ? savedInstanceState.getString("soap_url") : null;
        if (start == null || !start.startsWith(origin)) {
            start = "/m.html";
        } else {
            start = start.substring(origin.length());
        }
        navigate(start, true);
    }

    // ------------------------------------------------------------------
    // Брендинг, шрифты, шапка
    // ------------------------------------------------------------------

    private void applyBranding() {
        try {
            View title = findViewById(R.id.brand_title);
            if (title instanceof TextView) {
                ((TextView) title).setTypeface(typefaceBold());
            }
            if (subtitleView != null) {
                subtitleView.setTypeface(typefaceRegular());
            }
            for (TextView tab : tabs) {
                tab.setTypeface(typefaceMedium());
            }
            try {
                Bitmap logo = BitmapFactory.decodeStream(getAssets().open("branding/logo_at.png"));
                if (logo != null && logoView != null) {
                    logoView.setImageBitmap(logo);
                }
            } catch (Throwable ignored) {
            }
        } catch (Throwable ignored) {
        }
    }

    Typeface typefaceRegular() {
        return SoapTypefaces.regular(this);
    }

    Typeface typefaceMedium() {
        return SoapTypefaces.medium(this);
    }

    Typeface typefaceBold() {
        return SoapTypefaces.bold(this);
    }

    void updateHeader() {
        JSONObject s = getSettingsJson();
        if (subtitleView == null) {
            return;
        }
        if (s == null) {
            subtitleView.setText("soap.ynd.su");
            return;
        }
        String host = s.optString("instanceHost", "soap.ynd.su");
        String user = s.optBoolean("loggedIn", false) ? s.optString("nick", "") : "";
        subtitleView.setText(user.length() > 0 ? (host + " · " + user) : host);
    }

    JSONObject getSettingsJson() {
        if (!sLibLoaded) {
            return null;
        }
        try {
            return new JSONObject(nativeGetSettings());
        } catch (Throwable t) {
            return null;
        }
    }

    String localOrigin() {
        return origin;
    }

    String instanceOrigin() {
        JSONObject s = getSettingsJson();
        return s != null ? s.optString("instance", "https://soap.ynd.su") : "https://soap.ynd.su";
    }

    boolean isSilentInstallEnabled() {
        JSONObject s = getSettingsJson();
        return s != null && s.optBoolean("silentInstall", false);
    }

    void toastMsg(String message) {
        if (message != null && message.length() > 0) {
            android.widget.Toast.makeText(this, message, android.widget.Toast.LENGTH_SHORT).show();
        }
    }

    public void toast(String message) {
        toastMsg(message);
    }

    public String origin() {
        return origin;
    }

    int dp(int value) {
        return (int) (value * getResources().getDisplayMetrics().density + 0.5f);
    }

    void settingsClosed() {
        updateHeader();
    }

    void onInstanceChanged() {
        try {
            nativeResetUi();
        } catch (Throwable ignored) {
        }
        updateHeader();
        history.clear();
        navigate("/m.html", true);
    }

    void onAccountChanged() {
        updateHeader();
        if (chatMode && chat != null) {
            chat.openIn(chatContainer, chat.currentRoom());
        }
    }

    private Runnable afterStoragePermission;

    /** Просит доступ к общей папке «Загрузки» (Android 6+) и затем выполняет r. */
    void requestStoragePermissionThen(Runnable r) {
        if (android.os.Build.VERSION.SDK_INT < 23 || SoapDownloads.canWritePublic(this)) {
            r.run();
            return;
        }
        afterStoragePermission = r;
        try {
            requestPermissions(new String[]{android.Manifest.permission.WRITE_EXTERNAL_STORAGE}, 77);
        } catch (Throwable t) {
            afterStoragePermission = null;
            r.run();
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        Runnable r = afterStoragePermission;
        afterStoragePermission = null;
        if (requestCode == 77 && r != null) {
            r.run();
        }
    }

    void loadLocalUrl(String path) {
        if (path != null && path.length() > 0) {
            navigate(path, true);
        }
    }

    void openLoginScreen(String tab) {
        navigate("/login.html?tab=" + (tab == null ? "login" : tab), true);
    }

    // ------------------------------------------------------------------
    // Действия BlockRenderer.Host
    // ------------------------------------------------------------------

    public void onAction(JSONObject act) {
        handleAction(act);
    }

    public void onInputChanged(String id, String value) {
    }

    // ------------------------------------------------------------------
    // Навигация
    // ------------------------------------------------------------------

    private void showLoading(boolean show) {
        progress.setVisibility(show ? View.VISIBLE : View.GONE);
    }

    private void updateActiveTab(String localUrl) {
        int index = -1;
        try {
            String full = localUrl.startsWith("http") ? localUrl : (origin + localUrl);
            index = nativeSyncTab(full);
        } catch (Throwable ignored) {
        }
        activeTab = index;
        for (int i = 0; i < tabs.length; i++) {
            tabs[i].setSelected(i == index);
        }
    }

    /** Переход по локальному пути ("/m.html...") или внешнему URL. */
    void navigate(String rawUrl, boolean addToHistory) {
        if (rawUrl == null) {
            return;
        }
        String local = rawUrl.trim();
        if (local.length() == 0) {
            return;
        }
        if (local.startsWith(origin)) {
            local = local.substring(origin.length());
            if (local.length() == 0) {
                local = "/";
            }
        } else if (local.startsWith("http://") || local.startsWith("https://") || local.startsWith("mailto:") || local.startsWith("tel:")) {
            if (origin == null || !local.startsWith(origin)) {
                openExternal(local);
                return;
            }
        }
        if (!local.startsWith("/")) {
            local = "/" + local;
        }
        final String target = local;
        showLoading(true);
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    if (target.startsWith("/chat.html")) {
                        json = "{\"kind\":\"chat\",\"ok\":true,\"room\":\"" + extractRoom(target) + "\"}";
                    } else if (target.startsWith("/search.html")) {
                        String q = queryParam(target, "q");
                        int page = parseInt(queryParam(target, "page"), 1);
                        if (q.length() == 0) {
                            q = "";
                        }
                        json = nativeSearch(q, page);
                    } else if (target.startsWith("/soft.html")) {
                        String store = queryParam(target, "store");
                        if (store.length() == 0 || "luna".equals(store)) {
                            store = "oddmarket";
                        }
                        String q = queryParam(target, "q");
                        String cat = queryParam(target, "cat");
                        int page = parseInt(queryParam(target, "page"), 1);
                        json = nativeSoft(store, cat, q, page);
                    } else {
                        json = nativeLoadUrl(origin + target);
                    }
                } catch (Throwable t) {
                    json = "{\"ok\":false,\"error\":\"Ошибка ядра: " + escJson(String.valueOf(t)) + "\"}";
                }
                final String result = json;
                ui.post(new Runnable() {
                    public void run() {
                        showLoading(false);
                        applyNavigation(target, result, addToHistory);
                    }
                });
            }
        }, "soap-nav").start();
    }

    private void applyNavigation(String localUrl, String json, boolean addToHistory) {
        JSONObject r;
        try {
            r = new JSONObject(json);
        } catch (Throwable t) {
            toastMsg("Ошибка ответа ядра");
            return;
        }
        if (r.has("redirect") && !r.isNull("redirect")) {
            String next = r.optString("redirect");
            if (next.startsWith(origin)) {
                next = next.substring(origin.length());
            }
            if (next.startsWith("http")) {
                openExternal(next);
            } else {
                navigate(next, addToHistory);
            }
            return;
        }
        if (r.has("external") && !r.isNull("external") && !r.optString("external").isEmpty()) {
            openExternal(r.optString("external"));
            return;
        }
        if (!r.optBoolean("ok", true) && r.has("error")) {
            toastMsg(r.optString("error"));
            if (!r.has("blocks")) {
                return;
            }
        }
        String kind = r.optString("kind", "");
        String page = r.optString("page", "");
        if ("chat".equals(kind) || "chat".equals(page) || localUrl.startsWith("/chat.html")) {
            // Нативный экран чата.
            chatMode = true;
            contentScroll.setVisibility(View.GONE);
            chatContainer.setVisibility(View.VISIBLE);
            String room = r.optString("room", extractRoom(localUrl));
            currentUrl = origin + (localUrl.startsWith("/chat.html") ? "/chat.html" : localUrl);
            pageTitle = "Чат@soap";
            updateActiveTab("/chat.html");
            chat.openIn(chatContainer, room);
            if (addToHistory) {
                pushHistory(localUrl.startsWith("/chat.html") ? localUrl : "/chat.html");
            }
            return;
        }
        // Обычная страница/блоки.
        if (chatMode) {
            chatMode = false;
            chat.pause();
        }
        contentScroll.setVisibility(View.VISIBLE);
        chatContainer.setVisibility(View.GONE);
        currentPage = r;
        pageTitle = r.optString("title", "Soap");
        currentUrl = r.optString("url", origin + localUrl);
        if (currentUrl.startsWith(origin)) {
            localUrl = currentUrl.substring(origin.length());
        }
        renderer.setPageUrl(currentUrl);
        renderer.render(contentScroll, r);
        updateActiveTab(localUrl);
        if (addToHistory) {
            pushHistory(localUrl);
        }
    }

    private void pushHistory(String localUrl) {
        if (!history.isEmpty() && history.get(history.size() - 1).equals(localUrl)) {
            return;
        }
        history.add(localUrl);
        if (history.size() > 60) {
            history.remove(0);
        }
    }

    private void reloadCurrent() {
        if (chatMode) {
            chat.openIn(chatContainer, chat.currentRoom());
        } else if (currentUrl.startsWith(origin)) {
            navigate(currentUrl.substring(origin.length()), false);
        } else {
            navigate("/m.html", false);
        }
    }

    private void onTabClicked(int index) {
        if (origin == null) {
            return;
        }
        if (activeTab == index) {
            if (chatMode && index == 2) {
                chat.openIn(chatContainer, chat.currentRoom());
            } else {
                contentScroll.scrollTo(0, 0);
            }
            return;
        }
        String target;
        try {
            target = nativeOnTabSelected(index, currentUrl);
        } catch (Throwable t) {
            target = null;
        }
        if (target == null || target.length() == 0) {
            // Уже в этом разделе — обновляем.
            reloadCurrent();
            return;
        }
        if (target.startsWith(origin)) {
            target = target.substring(origin.length());
        }
        navigate(target, true);
    }

    private void openExternal(String url) {
        if (url == null || url.length() == 0) {
            return;
        }
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            startActivity(intent);
        } catch (Throwable t) {
            toastMsg("Не удалось открыть ссылку");
        }
    }

    // ------------------------------------------------------------------
    // Обработка действий и форм
    // ------------------------------------------------------------------

    private void handleAction(JSONObject act) {
        if (act == null || act.length() == 0) {
            return;
        }
        // Простые переходы выполняем сразу, без похода в ядро.
        if (act.has("go") && !act.has("op")) {
            String go = act.optString("go", "");
            if (go.startsWith("/")) {
                navigate(go, true);
                return;
            }
            if (go.startsWith("soap://")) {
                navigate(go, true);
                return;
            }
        }
        if (act.has("ext") && !act.has("op")) {
            openExternal(act.optString("ext", ""));
            return;
        }
        if (act.has("dl") && !act.has("op")) {
            String url = act.optString("dl", "");
            String name = act.optString("name", "app");
            JSONObject page = currentPage != null ? currentPage : new JSONObject();
            if (page.has("instance")) {
                // Ссылка скачивания может быть относительной — игнорируем, API отдаёт абсолютные.
            }
            downloads.startDownload(url, name, currentUrl);
            return;
        }
        String op = act.optString("op", "");
        JSONObject fields = renderer != null ? renderer.fields() : new JSONObject();
        if ("search_input".equals(op) || "search_home".equals(op)) {
            String key = "search_home".equals(op) ? "mq" : "q";
            String q = fields.optString(key, "").trim();
            if (q.length() == 0) {
                toastMsg("Введите поисковый запрос");
                return;
            }
            navigate("/search.html?q=" + urlEncode(q), true);
            return;
        }
        if ("soft_search".equals(op)) {
            String q = fields.optString("softQ", "").trim();
            String store = act.optString("store", "oddmarket");
            String cat = act.optString("cat", "");
            StringBuilder url = new StringBuilder("/soft.html?store=").append(urlEncode(store));
            if (cat.length() > 0) {
                url.append("&cat=").append(urlEncode(cat));
            }
            if (q.length() > 0) {
                url.append("&q=").append(urlEncode(q));
            }
            navigate(url.toString(), true);
            return;
        }
        if ("open_settings".equals(op)) {
            settings.show();
            return;
        }
        if ("open_downloads".equals(op)) {
            downloads.showDownloadsList();
            return;
        }
        if ("zapret".equals(op)) {
            ZapretManager.showDialog(this);
            return;
        }
        if ("chat_login".equals(op) || "open_account".equals(op)) {
            openLoginScreen(act.optString("tab", "login"));
            return;
        }
        if ("reload".equals(op)) {
            reloadCurrent();
            return;
        }
        if ("chat_logout".equals(op)) {
            new Thread(new Runnable() {
                public void run() {
                    try {
                        nativeChatLogout();
                    } catch (Throwable ignored) {
                    }
                    ui.post(new Runnable() {
                        public void run() {
                            updateHeader();
                            reloadCurrent();
                        }
                    });
                }
            }, "soap-logout").start();
            return;
        }
        // Остальные действия — через ядро (аккаунт, погода, классификация onsubmit/onclick).
        runNativeAction(act, fields);
    }

    private void runNativeAction(final JSONObject act, final JSONObject fields) {
        final String pageJson = currentPage != null ? currentPage.toString() : "{}";
        showLoading(true);
        new Thread(new Runnable() {
            public void run() {
                String json;
                try {
                    json = nativeAction(act.toString(), fields.toString(), pageJson);
                } catch (Throwable t) {
                    json = "{\"ok\":false,\"toast\":\"Ошибка ядра: " + escJson(String.valueOf(t)) + "\"}";
                }
                final String result = json;
                ui.post(new Runnable() {
                    public void run() {
                        showLoading(false);
                        handleActionResult(result);
                    }
                });
            }
        }, "soap-action").start();
    }

    private void handleActionResult(String json) {
        JSONObject r;
        try {
            r = new JSONObject(json);
        } catch (Throwable t) {
            return;
        }
        if (r.has("toast") && !r.isNull("toast")) {
            toastMsg(r.optString("toast"));
        }
        if (r.has("openExternal") && !r.isNull("openExternal")) {
            openExternal(r.optString("openExternal"));
            return;
        }
        if (r.has("openLogin") && !r.isNull("openLogin")) {
            openLoginScreen(r.optString("openLogin", "login"));
            return;
        }
        if (r.has("openSettings")) {
            settings.show();
            return;
        }
        if (r.has("openDownloads")) {
            downloads.showDownloadsList();
            return;
        }
        if (r.has("openZapret")) {
            ZapretManager.showDialog(this);
            return;
        }
        if (r.has("prompt") && !r.isNull("prompt")) {
            showPrompt(r.optJSONObject("prompt"));
            return;
        }
        if (r.has("download") && !r.isNull("download")) {
            JSONObject d = r.optJSONObject("download");
            if (d != null) {
                downloads.startDownload(d.optString("url"), d.optString("name", "app"), currentUrl);
            }
            return;
        }
        if (r.has("append") && !r.isNull("append")) {
            if (renderer != null) {
                renderer.appendToInput("chatText", r.optString("append"));
            }
            return;
        }
        if (r.has("chatLoad")) {
            navigate("/chat.html#" + r.optJSONObject("chatLoad").optString("room", "general"), false);
            return;
        }
        if (r.optBoolean("reload", false)) {
            reloadCurrent();
            return;
        }
        if (r.has("load") && !r.isNull("load")) {
            navigate(r.optString("load"), true);
        }
    }

    private void showPrompt(final JSONObject prompt) {
        if (prompt == null) {
            return;
        }
        final String op = prompt.optString("op", "weather_city_set");
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = dp(18);
        box.setPadding(pad, dp(8), pad, 0);
        final EditText input = new EditText(this);
        input.setSingleLine(true);
        input.setTextSize(15f);
        input.setTypeface(typefaceRegular());
        input.setTextColor(0xffffffff);
        input.setHintTextColor(0xff748595);
        input.setText(prompt.optString("value", ""));
        input.setHint(prompt.optString("hint", ""));
        input.setBackgroundResource(R.drawable.bg_input);
        input.setPadding(dp(10), dp(9), dp(10), dp(9));
        box.addView(input);
        new AlertDialog.Builder(this)
                .setTitle(prompt.optString("title", "Ввод"))
                .setView(box)
                .setPositiveButton("OK", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int which) {
                        String city = input.getText().toString().trim();
                        if (city.length() == 0) {
                            return;
                        }
                        try {
                            JSONObject op2 = new JSONObject();
                            op2.put("op", op);
                            JSONObject f = new JSONObject();
                            f.put("city", city);
                            String res = nativeAction(op2.toString(), f.toString(), currentPage != null ? currentPage.toString() : "{}");
                            JSONObject r = new JSONObject(res);
                            if (r.has("toast")) {
                                toastMsg(r.optString("toast"));
                            }
                            if (r.optBoolean("reload", false)) {
                                reloadCurrent();
                            }
                        } catch (Throwable t) {
                            toastMsg("Ошибка: " + t);
                        }
                    }
                })
                .setNegativeButton("Отмена", null)
                .show();
    }

    // ------------------------------------------------------------------
    // Меню
    // ------------------------------------------------------------------

    @Override
    public void onBackPressed() {
        if (menuPopup != null && menuPopup.isShowing()) {
            menuPopup.dismiss();
            return;
        }
        if (history.size() > 1) {
            history.remove(history.size() - 1);
            String prev = history.get(history.size() - 1);
            history.remove(history.size() - 1);
            navigate(prev, true);
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        if (currentUrl != null && currentUrl.startsWith(origin == null ? "" : origin)) {
            outState.putString("soap_url", currentUrl);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        dismissMenu();
        if (chat != null) {
            chat.pause();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (chat != null && chatMode) {
            chat.resume();
        }
    }

    @Override
    protected void onDestroy() {
        dismissMenu();
        if (chat != null) {
            chat.destroy();
        }
        if (downloads != null) {
            downloads.destroy();
        }
        if (settings != null) {
            settings.onDestroy();
        }
        if (sLibLoaded) {
            try {
                nativeStop();
            } catch (Throwable ignored) {
            }
        }
        super.onDestroy();
    }

    private void dismissMenu() {
        if (menuPopup != null) {
            try {
                if (menuPopup.isShowing()) {
                    menuPopup.dismiss();
                }
            } catch (Throwable ignored) {
            }
            menuPopup = null;
        }
    }

    private void showMenu() {
        dismissMenu();
        if (origin == null) {
            return;
        }
        JSONObject s = getSettingsJson();
        boolean loggedIn = s != null && s.optBoolean("loggedIn", false);

        ArrayList<Integer> ids = new ArrayList<Integer>();
        ArrayList<Integer> icons = new ArrayList<Integer>();
        ArrayList<String> labels = new ArrayList<String>();

        ids.add(1); icons.add(R.drawable.ic_refresh); labels.add("Обновить");
        ids.add(10); icons.add(R.drawable.ic_settings); labels.add("Настройки");
        ids.add(11); icons.add(R.drawable.ic_download); labels.add("Загрузки");
        ids.add(102); icons.add(R.drawable.ic_about); labels.add(loggedIn ? ("Аккаунт: " + s.optString("nick", "")) : "Войти в аккаунт");
        ids.add(7); icons.add(R.drawable.ic_about); labels.add("О приложении");
        if (ZapretManager.shouldOffer(this)) {
            ids.add(ACTION_ZAPRET2); icons.add(R.drawable.ic_zapret); labels.add("zapret2 (обход DPI)");
        }
        ids.add(9); icons.add(R.drawable.ic_exit); labels.add("Выход");

        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int pad = dp(4);
        panel.setPadding(pad, pad, pad, pad);

        LayoutInflater inflater = LayoutInflater.from(this);
        for (int i = 0; i < ids.size(); i++) {
            final int action = ids.get(i);
            View row = inflater.inflate(R.layout.item_menu, panel, false);
            ImageView icon = (ImageView) row.findViewById(R.id.menu_icon);
            TextView label = (TextView) row.findViewById(R.id.menu_label);
            icon.setImageResource(icons.get(i));
            label.setText(labels.get(i));
            if (action == 7 || action == ACTION_ZAPRET2) {
                panel.addView(Ui.divider(this), new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1));
            }
            row.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    dismissMenu();
                    onMenuItem(action);
                }
            });
            panel.addView(row, new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }

        ScrollView scroller = new ScrollView(this);
        scroller.setBackgroundResource(R.drawable.bg_menu_panel);
        scroller.setVerticalScrollBarEnabled(false);
        scroller.addView(panel, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        int width = dp(264);
        int available = getResources().getDisplayMetrics().heightPixels - dp(110);
        if (available < dp(160)) {
            available = dp(160);
        }
        int estimated = (ids.size() + 2) * dp(42) + dp(10);
        int popupHeight = estimated > available ? available : ViewGroup.LayoutParams.WRAP_CONTENT;
        menuPopup = new PopupWindow(scroller, width, popupHeight, true);
        menuPopup.setBackgroundDrawable(new ColorDrawable(0x00000000));
        menuPopup.setOutsideTouchable(true);
        menuPopup.setFocusable(true);
        try {
            menuPopup.showAsDropDown(menuButton, -(width - menuButton.getWidth()), dp(2));
        } catch (Throwable t) {
            menuPopup.showAtLocation(menuButton, Gravity.TOP | Gravity.RIGHT, dp(6), dp(52));
        }
    }

    private void onMenuItem(int action) {
        if (action == ACTION_ZAPRET2) {
            ZapretManager.showDialog(this);
            return;
        }
        if (action == 10) {
            settings.show();
            return;
        }
        if (action == 11) {
            downloads.showDownloadsList();
            return;
        }
        if (action == 102) {
            if (getSettingsJson() != null && getSettingsJson().optBoolean("loggedIn", false)) {
                settings.show();
            } else {
                openLoginScreen("login");
            }
            return;
        }
        if (action == 1) {
            reloadCurrent();
            return;
        }
        String json;
        try {
            json = nativeOnMenuAction(action, currentUrl == null ? "" : currentUrl,
                    pageTitle == null ? "" : pageTitle);
        } catch (Throwable t) {
            toastMsg("Ошибка ядра: " + t);
            return;
        }
        handleCommand(json);
    }

    /** JSON-команда от ядра (меню: закладки, «О приложении», выход и т.п.). */
    private void handleCommand(String json) {
        if (json == null) {
            return;
        }
        try {
            JSONObject o = new JSONObject(json);
            if (o.optBoolean("reload", false)) {
                reloadCurrent();
            }
            if (o.has("toast")) {
                toastMsg(o.optString("toast"));
            }
            if (o.has("share")) {
                shareText(o.optString("share"));
            }
            if (o.has("openExternal")) {
                openExternal(o.optString("openExternal"));
            }
            if (o.has("dialog")) {
                showCommandDialog(o.optJSONObject("dialog"));
            }
            if (o.optBoolean("finish", false)) {
                finish();
            }
        } catch (Throwable t) {
            toastMsg("Ошибка команды: " + t.getMessage());
        }
    }

    private void showCommandDialog(final JSONObject dialog) {
        if (dialog == null) {
            return;
        }
        final String title = dialog.optString("title", "Soap");
        final String message = dialog.optString("message", "");
        final String positive = dialog.optString("positive", "Закрыть");
        final JSONArray items = dialog.optJSONArray("items");
        final JSONObject neutral = dialog.optJSONObject("neutral");

        AlertDialog.Builder builder = new AlertDialog.Builder(this);
        builder.setTitle(title);
        if (items != null && items.length() > 0) {
            final String[] labels = new String[items.length()];
            final String[] loads = new String[items.length()];
            for (int i = 0; i < items.length(); i++) {
                JSONObject item = items.optJSONObject(i);
                labels[i] = item == null ? "" : item.optString("label", "");
                loads[i] = item == null ? "" : item.optString("load", "");
            }
            builder.setItems(labels, new DialogInterface.OnClickListener() {
                public void onClick(DialogInterface d, int which) {
                    if (loads[which].length() > 0) {
                        navigate(loads[which], true);
                    }
                }
            });
            if (message.length() > 0) {
                builder.setMessage(message);
            }
        } else if (message.length() > 0) {
            builder.setMessage(message);
        }
        builder.setPositiveButton(positive.length() > 0 ? positive : "Закрыть", null);
        if (neutral != null) {
            final String neutralLabel = neutral.optString("label", "");
            final int neutralAction = neutral.optInt("action", 0);
            final String neutralUrl = neutral.optString("url", "");
            if (neutralLabel.length() > 0) {
                builder.setNeutralButton(neutralLabel, new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int which) {
                        if (neutralAction > 0) {
                            onMenuItem(neutralAction);
                        } else if (neutralUrl.length() > 0) {
                            openExternal(neutralUrl);
                        }
                    }
                });
            }
        }
        builder.show();
    }

    private void shareText(String text) {
        if (text == null || text.length() == 0) {
            return;
        }
        try {
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("text/plain");
            send.putExtra(Intent.EXTRA_TEXT, text);
            startActivity(Intent.createChooser(send, "Поделиться ссылкой"));
        } catch (Throwable t) {
            toastMsg("Не удалось открыть меню «Поделиться»");
        }
    }

    private void showFatal(String message) {
        progress.setVisibility(View.GONE);
        contentScroll.setVisibility(View.GONE);
        chatContainer.setVisibility(View.GONE);
        fatalView.setVisibility(View.VISIBLE);
        ((TextView) fatalView).setText(message);
    }

    // ------------------------------------------------------------------
    // Парсинг локальных URL
    // ------------------------------------------------------------------

    private static String extractRoom(String localUrl) {
        String room = "general";
        int hash = localUrl.indexOf('#');
        if (hash >= 0) {
            room = localUrl.substring(hash + 1);
        }
        String q = queryParam(localUrl, "room");
        if (q.length() > 0) {
            room = q;
        }
        StringBuilder sb = new StringBuilder();
        String r = room == null ? "" : room.trim();
        for (int i = 0; i < r.length(); i++) {
            char c = r.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-') {
                sb.append(c);
            }
        }
        return sb.length() == 0 ? "general" : sb.toString();
    }

    private static String queryParam(String target, String name) {
        int q = target.indexOf('?');
        if (q < 0) {
            return "";
        }
        String query = target.substring(q + 1);
        int hash = query.indexOf('#');
        if (hash >= 0) {
            query = query.substring(0, hash);
        }
        String[] pairs = query.split("&");
        for (String pair : pairs) {
            int eq = pair.indexOf('=');
            String k = eq >= 0 ? pair.substring(0, eq) : pair;
            String v = eq >= 0 ? pair.substring(eq + 1) : "";
            if (k.equals(name)) {
                return urlDecode(v);
            }
        }
        return "";
    }

    private static String urlDecode(String s) {
        try {
            return java.net.URLDecoder.decode(s, "UTF-8");
        } catch (Throwable t) {
            return s;
        }
    }

    private static String urlEncode(String s) {
        try {
            return URLEncoder.encode(s, "UTF-8");
        } catch (UnsupportedEncodingException e) {
            return s;
        }
    }

    private static int parseInt(String s, int def) {
        try {
            int n = Integer.parseInt(s.trim());
            return n < 1 ? def : n;
        } catch (Throwable t) {
            return def;
        }
    }

    private static String escJson(String s) {
        return s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", " ");
    }
}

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
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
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

import java.lang.reflect.Constructor;
import java.util.ArrayList;

/**
 * Soap 2.5 — тонкий Java-хост (Android 2.3.3+).
 *
 * Вся логика — в Rust-ядре (libsoap.so): локальный HTTP-прокси к инстанции
 * soap (по умолчанию https://soap.ynd.su), встроенная Holo-тема, закладки,
 * настройки, аккаунт и фоновые загрузки APK. Java отвечает только за нативный
 * интерфейс: Holo-бар с логотипом и вкладками, WebView, прогресс,
 * overflow-меню, настройки, диалоги и установку APK.
 */
public class MainActivity extends Activity {
    private static final String FOCUS_SEARCH_TOKEN = "__focus_search__";
    private static final int ACTION_ZAPRET2 = 100;

    // JNI-функции из src/lib.rs (package-private — нужны SoapDownloads/SoapSettings).
    static native int nativeStart(String filesDir);
    static native void nativeStop();
    static native void nativeOnPageStarted(String url);
    static native void nativeOnPageFinished(String url);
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

    private WebView webView;
    private ProgressBar progress;
    private TextView[] tabs;
    private ImageButton menuButton;
    private TextView subtitleView;
    private ImageView logoView;
    private View fatalView;

    private String origin;
    private String currentUrl = "";
    private String pageTitle = "";
    private PopupWindow menuPopup;
    private int activeTab = -1;

    private SoapDownloads downloads;
    private SoapSettings settings;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        webView = (WebView) findViewById(R.id.webview);
        progress = (ProgressBar) findViewById(R.id.progress);
        menuButton = (ImageButton) findViewById(R.id.btn_menu);
        subtitleView = (TextView) findViewById(R.id.subtitle);
        logoView = (ImageView) findViewById(R.id.logo);
        fatalView = findViewById(R.id.fatal);
        tabs = new TextView[]{
                (TextView) findViewById(R.id.tab_home),
                (TextView) findViewById(R.id.tab_search),
                (TextView) findViewById(R.id.tab_chat),
                (TextView) findViewById(R.id.tab_soft)
        };

        applyFontsToInterface();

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

        int port;
        try {
            port = nativeStart(getFilesDir().getAbsolutePath());
        } catch (Throwable t) {
            showFatal("Ошибка запуска ядра приложения:\n" + t);
            return;
        }
        if (port <= 0) {
            showFatal("Не удалось запустить локальный прокси-сервер.\nПопробуйте перезапустить приложение.");
            return;
        }
        origin = "http://127.0.0.1:" + port;

        configureWebView();
        updateHeader(null);

        String startUrl = null;
        if (savedInstanceState != null) {
            startUrl = savedInstanceState.getString("soap_url");
        }
        if (startUrl == null || !startUrl.startsWith(origin)) {
            startUrl = origin + "/m.html";
        }
        currentUrl = startUrl;
        webView.loadUrl(startUrl);
    }

    // ------------------------------------------------------------------
    // Шрифты, логотип, шапка
    // ------------------------------------------------------------------

    private void applyFontsToInterface() {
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
            // Логотип @ (в стиле сайта) из ресурсов приложения.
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

    /** Обновляет подпись в шапке (хост инстанции) и возвращает JSON настроек. */
    JSONObject updateHeader(JSONObject known) {
        JSONObject s = known != null ? known : getSettingsJson();
        if (s != null && subtitleView != null) {
            String host = s.optString("instanceHost", "soap.ynd.su");
            String user = s.optBoolean("loggedIn", false) ? s.optString("nick", "") : "";
            subtitleView.setText(user.length() > 0 ? (host + " · " + user) : host);
        }
        return s;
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

    int dp(int value) {
        return (int) (value * getResources().getDisplayMetrics().density + 0.5f);
    }

    /** Вызывается после смены инстанции в настройках: перезапускаем главную. */
    void onInstanceChanged() {
        updateHeader(null);
        if (webView != null && origin != null) {
            currentUrl = origin + "/m.html";
            webView.loadUrl(currentUrl);
        }
    }

    /** Вызывается после входа/выхода в настройках: обновляем шапку и чат. */
    void onAccountChanged() {
        updateHeader(null);
        if (webView != null && currentUrl != null && currentUrl.contains("/chat.html")) {
            webView.reload();
        }
    }

    void settingsClosed() {
        updateHeader(null);
    }

    void loadLocalUrl(String path) {
        if (webView != null && origin != null) {
            webView.loadUrl(origin + path);
        }
    }

    // ------------------------------------------------------------------
    // WebView
    // ------------------------------------------------------------------

    private void configureWebView() {
        WebSettings s = webView.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setLoadsImagesAutomatically(true);
        s.setSupportZoom(true);
        s.setBuiltInZoomControls(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setJavaScriptCanOpenWindowsAutomatically(false);
        s.setAllowFileAccess(false);
        s.setDefaultTextEncodingName("utf-8");
        s.setSupportMultipleWindows(false);
        try {
            s.setRenderPriority(WebSettings.RenderPriority.HIGH);
        } catch (Throwable ignored) {
        }
        try {
            // Кэш статики (иконки, CSS) ускоряет повторные открытия на старых телефонах.
            s.setCacheMode(WebSettings.LOAD_DEFAULT);
        } catch (Throwable ignored) {
        }

        webView.setScrollBarStyle(View.SCROLLBARS_INSIDE_OVERLAY);
        webView.setBackgroundColor(Color.rgb(10, 14, 19));
        webView.setWebViewClient(new SoapWebViewClient());
        webView.setWebChromeClient(new SoapChromeClient());
        webView.addJavascriptInterface(createBridge(), "SoapHolo");
    }

    private Object createBridge() {
        if (Build.VERSION.SDK_INT >= 17) {
            try {
                // HoloBridge17 ссылается на android.webkit.JavascriptInterface,
                // которого нет на Android 2.3, поэтому класс грузим только на 4.2+.
                Class<?> cls = Class.forName("su.ynd.soap.HoloBridge17");
                Constructor<?> ctor = cls.getConstructor(MainActivity.class);
                return ctor.newInstance(this);
            } catch (Throwable ignored) {
            }
        }
        return new HoloBridge(this);
    }

    private void showFatal(String message) {
        if (webView != null) {
            webView.setVisibility(View.GONE);
        }
        progress.setVisibility(View.GONE);
        fatalView.setVisibility(View.VISIBLE);
        ((TextView) fatalView).setText(message);
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        if (currentUrl != null && currentUrl.length() > 0) {
            outState.putString("soap_url", currentUrl);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        dismissMenu();
        try {
            // Останавливаем таймеры WebView (опросы чата), пока приложение в фоне.
            if (webView != null) {
                webView.pauseTimers();
            }
        } catch (Throwable ignored) {
        }
        if (Build.VERSION.SDK_INT >= 11) {
            try {
                if (webView != null) {
                    webView.onPause();
                }
            } catch (Throwable ignored) {
            }
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        try {
            if (webView != null) {
                webView.resumeTimers();
            }
        } catch (Throwable ignored) {
        }
        if (Build.VERSION.SDK_INT >= 11) {
            try {
                if (webView != null) {
                    webView.onResume();
                }
            } catch (Throwable ignored) {
            }
        }
    }

    @Override
    public void onBackPressed() {
        if (menuPopup != null && menuPopup.isShowing()) {
            menuPopup.dismiss();
            return;
        }
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
        } else {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        dismissMenu();
        if (downloads != null) {
            downloads.destroy();
        }
        if (settings != null) {
            settings.onDestroy();
        }
        if (webView != null) {
            try {
                webView.stopLoading();
                webView.setWebViewClient(null);
                webView.destroy();
            } catch (Throwable ignored) {
            }
            webView = null;
        }
        if (sLibLoaded) {
            try {
                nativeStop();
            } catch (Throwable ignored) {
            }
        }
        super.onDestroy();
    }

    // ------------------------------------------------------------------
    // Вкладки
    // ------------------------------------------------------------------

    private void onTabClicked(int index) {
        if (origin == null || webView == null) {
            return;
        }
        String target;
        try {
            target = nativeOnTabSelected(index, currentUrl == null ? "" : currentUrl);
        } catch (Throwable t) {
            return;
        }
        if (target == null || target.length() == 0) {
            return;
        }
        if (FOCUS_SEARCH_TOKEN.equals(target)) {
            focusSearchInPage();
            return;
        }
        webView.loadUrl(target);
    }

    private void focusSearchInPage() {
        if (webView == null) {
            return;
        }
        webView.loadUrl("javascript:(function(){try{"
                + "if(window.SoapHoloFocusSearch){window.SoapHoloFocusSearch();return;}"
                + "var i=document.querySelector('#menuWrap input.q,.m-search-input,#hdrSearch input[type=\"text\"]');"
                + "if(i){i.focus();}"
                + "}catch(e){}})();");
    }

    private void setActiveTab(int index) {
        activeTab = index;
        for (int i = 0; i < tabs.length; i++) {
            tabs[i].setSelected(i == index);
        }
    }

    // ------------------------------------------------------------------
    // WebView-клиенты
    // ------------------------------------------------------------------

    private class SoapWebViewClient extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, String url) {
            if (url == null) {
                return false;
            }
            if (origin != null && url.startsWith(origin)) {
                return false;
            }
            if (url.startsWith("about:") || url.startsWith("javascript:") || url.startsWith("data:")) {
                return false;
            }
            openExternal(url);
            return true;
        }

        @Override
        public void onPageStarted(WebView view, String url, Bitmap favicon) {
            if (url != null) {
                currentUrl = url;
                try {
                    nativeOnPageStarted(url);
                } catch (Throwable ignored) {
                }
            }
            try {
                setActiveTab(nativeSyncTab(url == null ? "" : url));
            } catch (Throwable ignored) {
            }
            progress.setProgress(5);
            progress.setVisibility(View.VISIBLE);
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            if (url != null) {
                currentUrl = url;
                try {
                    nativeOnPageFinished(url);
                } catch (Throwable ignored) {
                }
            }
            pageTitle = view.getTitle();
            try {
                setActiveTab(nativeSyncTab(url == null ? "" : url));
            } catch (Throwable ignored) {
            }
            progress.setVisibility(View.GONE);
        }
    }

    private class SoapChromeClient extends WebChromeClient {
        @Override
        public void onProgressChanged(WebView view, int newProgress) {
            if (newProgress >= 100) {
                progress.setVisibility(View.GONE);
            } else {
                progress.setVisibility(View.VISIBLE);
                progress.setProgress(newProgress);
            }
        }
    }

    // ------------------------------------------------------------------
    // Overflow-меню в стиле Holo ActionBar
    // ------------------------------------------------------------------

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

        boolean themeOn = true;
        JSONObject s = getSettingsJson();
        if (s != null) {
            themeOn = s.optBoolean("holoTheme", true);
        } else {
            try {
                themeOn = nativeIsHoloTheme();
            } catch (Throwable ignored) {
            }
        }
        boolean loggedIn = s != null && s.optBoolean("loggedIn", false);

        ArrayList<Integer> ids = new ArrayList<Integer>();
        ArrayList<Integer> icons = new ArrayList<Integer>();
        ArrayList<String> labels = new ArrayList<String>();

        ids.add(1); icons.add(R.drawable.ic_refresh); labels.add("Обновить");
        ids.add(10); icons.add(R.drawable.ic_settings); labels.add("Настройки");
        ids.add(2); icons.add(R.drawable.ic_star); labels.add("Добавить в закладки");
        ids.add(3); icons.add(R.drawable.ic_bookmarks); labels.add("Закладки");
        ids.add(4); icons.add(R.drawable.ic_theme); labels.add(themeOn ? "Тема Holo: включена" : "Тема Holo: выключена");
        ids.add(5); icons.add(R.drawable.ic_share); labels.add("Поделиться");
        ids.add(6); icons.add(R.drawable.ic_external); labels.add("Открыть в браузере");
        ids.add(11); icons.add(R.drawable.ic_download); labels.add("Загрузки");
        ids.add(102); icons.add(R.drawable.ic_about); labels.add(loggedIn ? ("Аккаунт: " + s.optString("nick", "")) : "Войти в аккаунт");
        ids.add(7); icons.add(R.drawable.ic_about); labels.add("О приложении");
        ids.add(8); icons.add(R.drawable.ic_clear); labels.add("Очистить закладки");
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
                // перед «О приложении» и zapret2 — тонкий разделитель как в Holo-меню
                View sep = new View(this);
                sep.setBackgroundColor(0xff263747);
                panel.addView(sep, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1));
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

        // На маленьких экранах (320x480) список пунктов выше доступного места,
        // поэтому кладём его в ScrollView с ограничением высоты.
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
            settings.show();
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

    /** Выполняет JSON-команду, возвращённую Rust-ядром. */
    private void handleCommand(String json) {
        if (json == null) {
            return;
        }
        try {
            JSONObject o = new JSONObject(json);
            if (o.optBoolean("reload", false)) {
                if (webView != null) {
                    if (currentUrl != null && currentUrl.startsWith(origin)) {
                        webView.reload();
                    } else {
                        webView.loadUrl(origin + "/m.html");
                    }
                }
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
                    if (webView != null && loads[which].length() > 0) {
                        webView.loadUrl(loads[which]);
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

    // ------------------------------------------------------------------
    // Вызовы из JS-моста
    // ------------------------------------------------------------------

    public void bridgeOpenExternal(final String url) {
        runOnUiThread(new Runnable() {
            public void run() {
                openExternal(url);
            }
        });
    }

    public void bridgeToast(final String message) {
        runOnUiThread(new Runnable() {
            public void run() {
                toastMsg(message);
            }
        });
    }

    public void bridgeDownload(final String url, final String title, final String referer) {
        if (downloads != null) {
            downloads.startFromBridge(url, title, referer);
        }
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

    private void openExternal(String url) {
        if (url == null || url.length() == 0) {
            return;
        }
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        } catch (Throwable t) {
            toastMsg("Не удалось открыть ссылку");
        }
    }
}

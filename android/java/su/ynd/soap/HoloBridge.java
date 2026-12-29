package su.ynd.soap;

/**
 * JS-мост SoapHolo для Android 2.3–4.1 (API 10–16): в этих версиях
 * addJavascriptInterface открывает все public-методы без аннотаций.
 * Для API 17+ используется наследник {@link HoloBridge17} с @JavascriptInterface.
 */
public class HoloBridge {
    protected final MainActivity activity;

    public HoloBridge(MainActivity activity) {
        this.activity = activity;
    }

    public void openExternal(String url) {
        activity.bridgeOpenExternal(url);
    }

    public void toast(String message) {
        activity.bridgeToast(message);
    }

    public String getVersion() {
        return "2.5";
    }

    /** Скачивание APK из «Софта» силами Rust-ядра (TLS, редиректы, прогресс). */
    public void download(String url, String title, String referer) {
        activity.bridgeDownload(url, title, referer);
    }
}

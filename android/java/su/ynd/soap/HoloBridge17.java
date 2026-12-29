package su.ynd.soap;

import android.webkit.JavascriptInterface;

/**
 * JS-мост для Android 4.2+ (API 17+): начиная с API 17 WebView вызывает
 * только методы, помеченные @JavascriptInterface. Класс загружается только
 * при SDK_INT >= 17 (через reflection), чтобы не упоминать несуществующую
 * на Android 2.3 аннотацию.
 */
public class HoloBridge17 extends HoloBridge {
    public HoloBridge17(MainActivity activity) {
        super(activity);
    }

    @Override
    @JavascriptInterface
    public void openExternal(String url) {
        super.openExternal(url);
    }

    @Override
    @JavascriptInterface
    public void toast(String message) {
        super.toast(message);
    }

    @Override
    @JavascriptInterface
    public String getVersion() {
        return super.getVersion();
    }

    @Override
    @JavascriptInterface
    public void download(String url, String title, String referer) {
        super.download(url, title, referer);
    }
}

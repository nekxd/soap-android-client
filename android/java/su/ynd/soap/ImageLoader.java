package su.ynd.soap;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Handler;
import android.os.Looper;
import android.widget.ImageView;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Загрузчик картинок для нативного UI (иконки приложений, игр, погоды).
 * Внешние URL (https://lime.alwaysdata.net/...) идут через локальный прокси
 * {@code /__holo/fetch?url=...} — TLS делает Rust-ядро, поэтому картинки
 * грузятся и на Android 2.3.3. Кэш — LRU на 96 картинок в памяти.
 */
final class ImageLoader {
    interface Callback {
        void onBitmap(Bitmap bitmap);
    }

    private static ImageLoader instance;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService pool = Executors.newFixedThreadPool(3);
    private final LinkedHashMap<String, Bitmap> cache = new LinkedHashMap<String, Bitmap>(64, 0.75f, true) {
        @Override
        protected boolean removeEldestEntry(Map.Entry<String, Bitmap> eldest) {
            return size() > 96;
        }
    };
    private volatile String origin = "";

    private ImageLoader() {
    }

    static synchronized ImageLoader get() {
        if (instance == null) {
            instance = new ImageLoader();
        }
        return instance;
    }

    void setOrigin(String origin) {
        this.origin = origin == null ? "" : origin;
    }

    void load(final String url, final ImageView view) {
        if (url == null || url.length() == 0) {
            return;
        }
        final String key = url;
        view.setTag(key);
        synchronized (cache) {
            Bitmap cached = cache.get(key);
            if (cached != null) {
                view.setImageBitmap(cached);
                return;
            }
        }
        view.setImageDrawable(null);
        pool.submit(new Runnable() {
            public void run() {
                final Bitmap bm = fetchBitmap(key);
                if (bm == null) {
                    return;
                }
                synchronized (cache) {
                    cache.put(key, bm);
                }
                main.post(new Runnable() {
                    public void run() {
                        if (key.equals(view.getTag())) {
                            view.setImageBitmap(bm);
                        }
                    }
                });
            }
        });
    }

    /** Для отладки: адрес, по которому загрузчик реально качает картинку. */
    String debugProxyUrl(String url) {
        if (url.startsWith("http://") || url.startsWith("https://")) {
            try {
                return origin + "/__holo/fetch/" + URLEncoder.encode(url, "UTF-8").replace("+", "%20");
            } catch (Throwable ignored) {
            }
        }
        return url;
    }

    private Bitmap fetchBitmap(String url) {
        HttpURLConnection conn = null;
        try {
            String target = url;
            if (!(url.startsWith(origin + "/") || url.startsWith(origin + "?"))) {
                if (url.startsWith("http://") || url.startsWith("https://")) {
                    target = origin + "/__holo/fetch/" + URLEncoder.encode(url, "UTF-8").replace("+", "%20");
                } else {
                    return null;
                }
            }
            conn = (HttpURLConnection) new URL(target).openConnection();
            conn.setConnectTimeout(12000);
            conn.setReadTimeout(25000);
            conn.setRequestProperty("Accept", "image/*,*/*");
            int code = conn.getResponseCode();
            if (code != 200) {
                return null;
            }
            InputStream in = conn.getInputStream();
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
                if (out.size() > 2 * 1024 * 1024) {
                    return null;
                }
            }
            in.close();
            byte[] data = out.toByteArray();
            Bitmap bm = BitmapFactory.decodeByteArray(data, 0, data.length);
            return bm;
        } catch (Throwable t) {
            return null;
        } finally {
            if (conn != null) {
                try {
                    conn.disconnect();
                } catch (Throwable ignored) {
                }
            }
        }
    }
}

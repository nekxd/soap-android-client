package su.ynd.soap;

import android.graphics.Typeface;
import android.os.Build;

/**
 * Шрифт Roboto для нативного интерфейса.
 *
 * На Android 4.0+ Roboto уже системный (Typeface.SANS_SERIF), а на Android
 * 2.3–3.x его нет. Чтобы не тащить 1,5 МБ TTF в assets ради старых версий,
 * извлекаем нужное начертание из встроенного в libsoap.so шрифта (тот же
 * Roboto, что отдаётся теме сайта) во временный файл и создаём Typeface.
 * Если что-то не получилось — остаётся системный sans-serif.
 */
final class SoapTypefaces {
    private static Typeface regular;
    private static Typeface medium;
    private static Typeface bold;

    private SoapTypefaces() {
    }

    static Typeface regular(MainActivity act) {
        if (regular == null) {
            regular = load(act, 0);
        }
        return regular;
    }

    static Typeface medium(MainActivity act) {
        if (medium == null) {
            medium = load(act, 1);
        }
        return medium;
    }

    static Typeface bold(MainActivity act) {
        if (bold == null) {
            bold = load(act, 2);
        }
        return bold;
    }

    private static Typeface load(MainActivity act, int which) {
        Typeface system = which == 2 ? Typeface.DEFAULT_BOLD
                : (which == 1 ? Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD) : Typeface.SANS_SERIF);
        try {
            // На Android 4.0+ системный Roboto уже подходит.
            if (Build.VERSION.SDK_INT >= 14) {
                Typeface tf = Typeface.create("sans-serif", which == 2 ? Typeface.BOLD
                        : (which == 1 ? Typeface.BOLD : Typeface.NORMAL));
                return tf != null ? tf : system;
            }
            byte[] data = MainActivity.nativeFont(which);
            if (data == null || data.length < 1000) {
                return system;
            }
            java.io.File dir = new java.io.File(act.getFilesDir(), "fonts");
            if (!dir.exists()) {
                //noinspection ResultOfMethodCallIgnored
                dir.mkdirs();
            }
            String name = which == 0 ? "Roboto-Regular.ttf" : (which == 1 ? "Roboto-Medium.ttf" : "Roboto-Bold.ttf");
            java.io.File file = new java.io.File(dir, name);
            if (!file.exists() || file.length() != data.length) {
                java.io.FileOutputStream fos = new java.io.FileOutputStream(file);
                try {
                    fos.write(data);
                } finally {
                    fos.close();
                }
            }
            Typeface tf = Typeface.createFromFile(file);
            return tf != null ? tf : system;
        } catch (Throwable t) {
            return system;
        }
    }
}

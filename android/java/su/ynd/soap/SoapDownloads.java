package su.ynd.soap;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.provider.Settings;
import android.os.Looper;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.Date;
import java.util.Locale;

/**
 * Загрузки APK из раздела «Софт» и их установка.
 *
 * Само скачивание выполняет Rust-ядро (JNI nativeStartDownload/Status/Cancel):
 * так работает современный TLS даже на Android 2.3.3 и поддерживаются
 * редиректы/прогресс/отмена. Java отвечает за диалог прогресса, список
 * скачанных файлов, обычную установку через установщик и (опционально)
 * тихую установку через root: su -c pm install -r -d <файл>.
 */
class SoapDownloads {
    private final MainActivity act;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private AlertDialog progressDialog;
    private Runnable pollRunnable;
    private boolean dialogClosedByUser;

    SoapDownloads(MainActivity activity) {
        this.act = activity;
    }

    // ------------------------------------------------------------------
    // Папка загрузок и имена файлов
    // ------------------------------------------------------------------

    /** Можно ли писать в общую папку «Загрузки» (нужно для установщика на Android < 7). */
    static boolean canWritePublic(android.content.Context ctx) {
        try {
            if (Build.VERSION.SDK_INT >= 23) {
                return ctx.checkSelfPermission(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
                        == PackageManager.PERMISSION_GRANTED;
            }
            return Environment.MEDIA_MOUNTED.equals(Environment.getExternalStorageState());
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * Папка загрузок. Приоритет:
     *   1) общая /sdcard/Download/Soap — её читает системный установщик на Android 2.3–6;
     *   2) /sdcard/Android/data/su.ynd.soap/files/Download/Soap — без разрешений на Android 4.4+;
     *   3) приватная filesDir/downloads — запасной вариант.
     */
    static File downloadsDir(android.content.Context ctx) {
        try {
            File pub = new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Soap");
            if (canWritePublic(ctx)) {
                if (!pub.exists()) {
                    //noinspection ResultOfMethodCallIgnored
                    pub.mkdirs();
                }
                if (pub.isDirectory() && pub.canWrite()) {
                    return pub;
                }
            }
        } catch (Throwable ignored) {
        }
        try {
            File ext = ctx.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
            if (ext != null) {
                File dir = new File(ext, "Soap");
                if (!dir.exists()) {
                    //noinspection ResultOfMethodCallIgnored
                    dir.mkdirs();
                }
                if (dir.isDirectory() && dir.canWrite()) {
                    return dir;
                }
            }
        } catch (Throwable ignored) {
        }
        File dir = new File(ctx.getFilesDir(), "downloads");
        if (!dir.exists()) {
            //noinspection ResultOfMethodCallIgnored
            dir.mkdirs();
        }
        return dir;
    }

    File downloadsDir() {
        return downloadsDir(act);
    }

    /** Все возможные папки загрузок (для списка и ContentProvider). */
    static File[] candidateDirs(android.content.Context ctx) {
        ArrayList<File> list = new ArrayList<File>();
        try {
            list.add(new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Soap"));
        } catch (Throwable ignored) {
        }
        try {
            File ext = ctx.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
            if (ext != null) {
                list.add(new File(ext, "Soap"));
            }
        } catch (Throwable ignored) {
        }
        list.add(new File(ctx.getFilesDir(), "downloads"));
        return list.toArray(new File[0]);
    }

    static String sanitizeName(String title) {
        String s = title == null ? "" : title.trim();
        s = s.replaceAll("[\\\\/:*?\"<>|\\r\\n\\t]", " ");
        s = s.replaceAll("\\s+", " ").trim();
        if (s.length() > 60) {
            s = s.substring(0, 60).trim();
        }
        if (s.length() == 0) {
            s = "app";
        }
        if (!s.toLowerCase(Locale.US).endsWith(".apk")) {
            s = s + ".apk";
        }
        return s;
    }

    private static String humanSize(long bytes) {
        if (bytes < 1024) {
            return bytes + " Б";
        }
        if (bytes < 1024 * 1024) {
            return String.format(Locale.US, "%.1f КБ", bytes / 1024.0);
        }
        return String.format(Locale.US, "%.1f МБ", bytes / (1024.0 * 1024.0));
    }

    // ------------------------------------------------------------------
    // Запуск загрузки
    // ------------------------------------------------------------------

    /** Вызывается из JS-моста (поток WebView) — переводим в UI-поток. */
    void startFromBridge(final String url, final String title, final String referer) {
        act.runOnUiThread(new Runnable() {
            public void run() {
                startDownload(url, title, referer);
            }
        });
    }

    private boolean storageAsked = false;

    void startDownload(final String url, final String title, final String referer) {
        if (url == null || url.trim().length() == 0) {
            act.toastMsg("Пустая ссылка на скачивание");
            return;
        }
        // На Android 6+ попросим доступ к общей папке «Загрузки» (не обязательно:
        // при отказе скачаем в /sdcard/Android/data/.../Download/Soap).
        if (Build.VERSION.SDK_INT >= 23 && !storageAsked && !canWritePublic(act) && act instanceof MainActivity) {
            storageAsked = true;
            ((MainActivity) act).requestStoragePermissionThen(new Runnable() {
                public void run() {
                    startDownloadNow(url, title, referer);
                }
            });
            return;
        }
        startDownloadNow(url, title, referer);
    }

    private void startDownloadNow(String url, String title, String referer) {
        String urlTrim = url.trim();
        String origin = act.localOrigin();
        String inst = act.instanceOrigin();
        // Ссылка могла указывать на локальный прокси (если сайт отдал
        // относительный адрес) — превращаем в адрес инстанции.
        if (origin != null && inst != null && urlTrim.startsWith(origin)) {
            urlTrim = inst + urlTrim.substring(origin.length());
        }
        String lower = urlTrim.toLowerCase(Locale.US);
        if (!lower.startsWith("http://") && !lower.startsWith("https://")) {
            act.toastMsg("Неподдерживаемая ссылка для скачивания");
            return;
        }
        String ref = null;
        if (referer != null && origin != null && inst != null && referer.startsWith(origin)) {
            ref = inst + referer.substring(origin.length());
        }

        String fileName = sanitizeName(title);
        File dir = downloadsDir();
        File dest = new File(dir, fileName);
        int n = 1;
        while (dest.exists()) {
            String base = fileName.substring(0, fileName.length() - 4);
            dest = new File(dir, base + "-" + n + ".apk");
            n++;
        }

        long id;
        try {
            id = MainActivity.nativeStartDownload(urlTrim, dest.getAbsolutePath(), fileName, ref == null ? "" : ref);
        } catch (Throwable t) {
            act.toastMsg("Не удалось запустить загрузку: " + t);
            return;
        }
        if (id <= 0) {
            act.toastMsg("Не удалось запустить загрузку (некорректная ссылка)");
            return;
        }
        act.toastMsg("Загрузка: " + fileName);
        showProgressDialog(id, dest);
    }

    // ------------------------------------------------------------------
    // Диалог прогресса
    // ------------------------------------------------------------------

    private TextView makeText(String text, float sizeSp, int color, boolean bold) {
        TextView tv = new TextView(act);
        tv.setText(text);
        tv.setTextSize(sizeSp);
        tv.setTextColor(color);
        if (bold) {
            tv.setTypeface(act.typefaceBold());
        } else {
            tv.setTypeface(act.typefaceRegular());
        }
        return tv;
    }

    private Button makeButton(String text, boolean primary) {
        Button b = new Button(act);
        b.setText(text);
        b.setTextSize(13f);
        b.setTypeface(act.typefaceMedium());
        b.setTextColor(primary ? 0xff04161f : 0xff66d3f0);
        b.setBackgroundResource(primary ? R.drawable.bg_button_primary : R.drawable.bg_button_ghost);
        b.setPadding(act.dp(14), act.dp(8), act.dp(14), act.dp(8));
        return b;
    }

    private void showProgressDialog(final long id, final File file) {
        dismissProgressDialog();

        final LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = act.dp(18);
        root.setPadding(pad, act.dp(14), pad, act.dp(10));

        final TextView titleView = makeText(file.getName(), 16f, 0xffffffff, true);
        titleView.setSingleLine(true);
        root.addView(titleView);

        final TextView statusView = makeText("Подготовка…", 13f, 0xffb9c6d2, false);
        LinearLayout.LayoutParams statusLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        statusLp.topMargin = act.dp(6);
        root.addView(statusView, statusLp);

        final ProgressBar progress = new ProgressBar(act, null, android.R.attr.progressBarStyleHorizontal);
        progress.setMax(100);
        progress.setProgressDrawable(act.getResources().getDrawable(R.drawable.progress_holo));
        LinearLayout.LayoutParams progLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, act.dp(8));
        progLp.topMargin = act.dp(10);
        root.addView(progress, progLp);

        final LinearLayout buttons = new LinearLayout(act);
        buttons.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams btnsLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        btnsLp.topMargin = act.dp(14);
        root.addView(buttons, btnsLp);

        final Button primary = makeButton("Отмена", false);
        final Button secondary = makeButton("Закрыть", true);
        LinearLayout.LayoutParams b1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        b1.rightMargin = act.dp(8);
        buttons.addView(primary, b1);
        buttons.addView(secondary, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        secondary.setVisibility(View.GONE);

        AlertDialog.Builder builder = new AlertDialog.Builder(act);
        builder.setView(root);
        builder.setCancelable(true);
        progressDialog = builder.create();
        progressDialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
            public void onDismiss(DialogInterface d) {
                // Пользователь закрыл окно (например, кнопкой «Назад»): сама
                // загрузка в ядре продолжается, файл появится в «Загрузках».
                dialogClosedByUser = true;
                stopPolling();
            }
        });
        dialogClosedByUser = false;
        progressDialog.show();

        final boolean[] cancelled = new boolean[]{false};
        final boolean[] installing = new boolean[]{false};

        primary.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                if (cancelled[0] || installing[0]) {
                    return;
                }
                if (primary.getTag() != null && "close".equals(primary.getTag())) {
                    dismissProgressDialog();
                    return;
                }
                if (primary.getTag() != null && "install".equals(primary.getTag())) {
                    primary.setTag("installing");
                    installing[0] = true;
                    primary.setEnabled(false);
                    statusView.setText("Установка…");
                    final boolean silent = act.isSilentInstallEnabled();
                    installApk(file, silent, new InstallCallback() {
                        public void onResult(boolean ok, String message) {
                            installing[0] = false;
                            if (dialogClosedByUser) {
                                return;
                            }
                            primary.setEnabled(true);
                            if (ok) {
                                statusView.setText(silent ? "Установлено через root (su)" : "Установщик открыт");
                                primary.setText("Закрыть");
                                primary.setTag("close");
                                secondary.setVisibility(View.GONE);
                            } else {
                                statusView.setText("Не удалось установить:\n" + message);
                                primary.setText(silent ? "Установить обычным способом" : "Повторить");
                                primary.setTag("install-normal");
                                secondary.setVisibility(View.VISIBLE);
                                secondary.setText("Закрыть");
                            }
                        }
                    }, primary, secondary, statusView, cancelled, installing);
                    return;
                }
                if (primary.getTag() != null && "install-normal".equals(primary.getTag())) {
                    primary.setTag("installing");
                    installing[0] = true;
                    primary.setEnabled(false);
                    statusView.setText("Открываю установщик…");
                    try {
                        startInstallIntent(file);
                        primary.setEnabled(true);
                        primary.setText("Закрыть");
                        primary.setTag("close");
                        secondary.setVisibility(View.GONE);
                        statusView.setText("Установщик открыт");
                    } catch (Throwable t) {
                        primary.setEnabled(true);
                        primary.setTag("install-normal");
                        statusView.setText("Не удалось открыть установщик: " + t);
                    }
                    return;
                }
                // Отмена загрузки.
                cancelled[0] = true;
                primary.setEnabled(false);
                primary.setText("Отмена…");
                try {
                    MainActivity.nativeCancelDownload(id);
                } catch (Throwable ignored) {
                }
            }
        });

        secondary.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                dismissProgressDialog();
            }
        });

        pollRunnable = new Runnable() {
            public void run() {
                if (dialogClosedByUser || progressDialog == null) {
                    return;
                }
                JSONObject st;
                try {
                    st = new JSONObject(MainActivity.nativeDownloadStatus(id));
                } catch (Throwable t) {
                    finishWithError(statusView, primary, secondary, "Ошибка опроса загрузки: " + t);
                    return;
                }
                if (!st.optBoolean("ok", false)) {
                    finishWithError(statusView, primary, secondary, st.optString("error", "Загрузка не найдена"));
                    return;
                }
                boolean done = st.optBoolean("done", false);
                long received = st.optLong("received", 0);
                long total = st.optLong("total", 0);
                int percent = st.optInt("percent", 0);
                if (!done) {
                    if (cancelled[0]) {
                        statusView.setText("Отмена загрузки…");
                    } else {
                        progress.setProgress(percent);
                        if (total > 0) {
                            statusView.setText("Скачано " + humanSize(received) + " из " + humanSize(total)
                                    + " (" + percent + "%)");
                        } else {
                            statusView.setText("Скачано " + humanSize(received) + "…");
                        }
                    }
                    handler.postDelayed(pollRunnable, 300);
                    return;
                }
                // Загрузка завершена.
                progress.setProgress(100);
                boolean success = st.optBoolean("success", false);
                try {
                    MainActivity.nativeReleaseDownload(id);
                } catch (Throwable ignored) {
                }
                if (!success) {
                    String err = st.optString("error", "неизвестная ошибка");
                    if (cancelled[0] || err.toLowerCase(Locale.US).contains("отменена")) {
                        err = "Загрузка отменена";
                    }
                    finishWithError(statusView, primary, secondary, err);
                    return;
                }
                progress.setVisibility(View.GONE);
                secondary.setVisibility(View.VISIBLE);
                secondary.setText("Закрыть");
                statusView.setText("Готово: " + humanSize(received) + ". Файл сохранён в «Загрузки».");

                final boolean silent = act.isSilentInstallEnabled();
                primary.setText(silent ? "Установить (root)" : "Установить");
                primary.setTag("install");
                primary.setEnabled(true);
                cancelled[0] = false;
                installing[0] = false;

                if (silent) {
                    // Тихая установка включена в настройках — пробуем сразу.
                    primary.performClick();
                }
            }
        };
        handler.postDelayed(pollRunnable, 250);
    }

    private void finishWithError(TextView statusView, Button primary, Button secondary, String message) {
        stopPolling();
        statusView.setText(message);
        primary.setEnabled(true);
        primary.setText("Закрыть");
        primary.setTag("close");
        primary.setBackgroundResource(R.drawable.bg_button_primary);
        primary.setTextColor(0xff04161f);
        secondary.setVisibility(View.GONE);
    }

    private void stopPolling() {
        if (pollRunnable != null) {
            handler.removeCallbacks(pollRunnable);
            pollRunnable = null;
        }
    }

    void dismissProgressDialog() {
        stopPolling();
        if (progressDialog != null) {
            try {
                if (progressDialog.isShowing()) {
                    progressDialog.dismiss();
                }
            } catch (Throwable ignored) {
            }
            progressDialog = null;
        }
    }

    /** Вызывается из MainActivity.onDestroy(), чтобы не держать диалог/хендлер. */
    void destroy() {
        dialogClosedByUser = true;
        stopPolling();
        dismissProgressDialog();
    }

    // ------------------------------------------------------------------
    // Установка APK
    // ------------------------------------------------------------------

    interface InstallCallback {
        void onResult(boolean ok, String message);
    }

    private void installApk(final File apk, final boolean silent, final InstallCallback cb,
                            final Button primary, final Button secondary, final TextView statusView,
                            final boolean[] cancelled, final boolean[] installing) {
        if (silent) {
            statusView.setText("Тихая установка через root (su)…");
            new Thread(new Runnable() {
                public void run() {
                    final String output = runRootInstall(apk);
                    final boolean ok = output.contains("Success");
                    act.runOnUiThread(new Runnable() {
                        public void run() {
                            cb.onResult(ok, ok ? "Success" : prettyRootError(output));
                        }
                    });
                }
            }, "soap-root-install").start();
        } else {
            try {
                boolean opened = startInstallIntent(apk);
                cb.onResult(opened, opened ? "Установщик открыт" : "Нужно разрешить установку неизвестных приложений");
            } catch (Throwable t) {
                cb.onResult(false, t.toString());
            }
        }
    }

    private static String prettyRootError(String output) {
        if (output == null || output.length() == 0) {
            return "нет ответа от su / pm install";
        }
        String o = output.trim();
        if (o.length() > 400) {
            o = o.substring(o.length() - 400);
        }
        return o;
    }

    /** Проверяет, что файл похож на APK (ZIP-магия PK\\x03\\x04). */
    static boolean looksLikeApk(File apk) {
        if (apk == null || !apk.isFile() || apk.length() < 1024) {
            return false;
        }
        java.io.FileInputStream in = null;
        try {
            in = new java.io.FileInputStream(apk);
            byte[] head = new byte[4];
            int n = in.read(head);
            return n == 4 && head[0] == 'P' && head[1] == 'K' && (head[2] == 3 || head[2] == 5 || head[2] == 7);
        } catch (Throwable t) {
            return false;
        } finally {
            if (in != null) {
                try {
                    in.close();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    /**
     * Открывает системный установщик APK.
     * На Android 7+ file:// запрещён — отдаём файл через свой ContentProvider;
     * на Android 8+ проверяем разрешение «Установка неизвестных приложений».
     */
    private boolean startInstallIntent(File apk) {
        if (!looksLikeApk(apk)) {
            throw new IllegalStateException("Файл повреждён или не является APK (" + apk.getName() + ")");
        }
        if (Build.VERSION.SDK_INT >= 26) {
            try {
                if (!act.getPackageManager().canRequestPackageInstalls()) {
                    act.toastMsg("Разрешите установку из этого приложения и нажмите «Установить» ещё раз");
                    Intent settingsIntent = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                            Uri.parse("package:" + act.getPackageName()));
                    settingsIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    act.startActivity(settingsIntent);
                    return false;
                }
            } catch (Throwable ignored) {
                // некоторые прошивки не имеют этого экрана — пробуем установить как обычно
            }
        }
        Intent intent = new Intent(Intent.ACTION_VIEW);
        Uri uri;
        if (Build.VERSION.SDK_INT >= 24) {
            uri = Uri.parse("content://" + SoapFileProvider.AUTHORITY + "/" + Uri.encode(apk.getName()));
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } else {
            uri = Uri.fromFile(apk);
        }
        intent.setDataAndType(uri, "application/vnd.android.package-archive");
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        act.startActivity(intent);
        return true;
    }

    /** Запускает `su -c pm install -r -d "<путь>"` с таймаутом, возвращает вывод. */
    private String runRootInstall(File apk) {
        Process process = null;
        try {
            String src = apk.getAbsolutePath();
            if (src.indexOf('"') >= 0 || src.indexOf('$') >= 0 || src.indexOf('`') >= 0) {
                return "Недопустимый путь к файлу: " + src;
            }
            // Копируем APK в /data/local/tmp: его читает и pm install, и системный
            // установщик на любых прошивках (включая Android 2.3–6 с приватным filesDir).
            String cmd = "cp \"" + src + "\" /data/local/tmp/soap_install.apk"
                    + " && chmod 644 /data/local/tmp/soap_install.apk"
                    + " && pm install -r -d /data/local/tmp/soap_install.apk";
            process = Runtime.getRuntime().exec(new String[]{"su", "-c", cmd});
            final Process p = process;
            final StringBuilder out = new StringBuilder();
            Thread reader = new Thread(new Runnable() {
                public void run() {
                    try {
                        BufferedReader br = new BufferedReader(new InputStreamReader(p.getInputStream()));
                        String line;
                        while ((line = br.readLine()) != null) {
                            out.append(line).append('\n');
                        }
                    } catch (Throwable ignored) {
                    }
                    try {
                        BufferedReader br = new BufferedReader(new InputStreamReader(p.getErrorStream()));
                        String line;
                        while ((line = br.readLine()) != null) {
                            out.append(line).append('\n');
                        }
                    } catch (Throwable ignored) {
                    }
                }
            });
            reader.setDaemon(true);
            reader.start();
            final Process fp = process;
            Thread killer = new Thread(new Runnable() {
                public void run() {
                    try {
                        Thread.sleep(45000);
                        fp.destroy();
                    } catch (Throwable ignored) {
                    }
                }
            });
            killer.setDaemon(true);
            killer.start();
            process.waitFor();
            killer.interrupt();
            reader.join(700);
            String text = out.toString();
            if (text.length() == 0) {
                text = "pm install завершился с кодом " + process.exitValue() + " (нет вывода)";
            }
            return text;
        } catch (Throwable t) {
            return "Ошибка запуска su: " + t;
        }
    }

    // ------------------------------------------------------------------
    // Список скачанных файлов
    // ------------------------------------------------------------------

    void showDownloadsList() {
        File dir = downloadsDir();
        File[] all = dir.listFiles();
        final ArrayList<File> files = new ArrayList<File>();
        if (all != null) {
            for (File f : all) {
                if (f.isFile() && f.getName().toLowerCase(Locale.US).endsWith(".apk")) {
                    files.add(f);
                }
            }
        }
        if (files.isEmpty()) {
            new AlertDialog.Builder(act)
                    .setTitle("Загрузки")
                    .setMessage("Скачанных программ пока нет.\n\nОткройте вкладку «Софт» и нажмите «Скачать» у нужного приложения — файл загрузится прямо в приложение и появится здесь.")
                    .setPositiveButton("Закрыть", null)
                    .show();
            return;
        }
        java.util.Collections.sort(files, new Comparator<File>() {
            public int compare(File a, File b) {
                // Long.compare появился только в API 19 — сравниваем вручную.
                long ma = a.lastModified();
                long mb = b.lastModified();
                if (ma == mb) {
                    return 0;
                }
                return ma < mb ? 1 : -1;
            }
        });
        final String[] labels = new String[files.size()];
        SimpleDateFormat fmt = new SimpleDateFormat("dd.MM.yyyy HH:mm", Locale.US);
        for (int i = 0; i < files.size(); i++) {
            File f = files.get(i);
            labels[i] = f.getName() + "\n" + humanSize(f.length()) + " · " + fmt.format(new Date(f.lastModified()));
        }
        new AlertDialog.Builder(act)
                .setTitle("Загрузки")
                .setItems(labels, new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int which) {
                        showFileActions(files.get(which));
                    }
                })
                .setNegativeButton("Закрыть", null)
                .show();
    }

    private void showFileActions(final File apk) {
        final boolean silent = act.isSilentInstallEnabled();
        String message = "Размер: " + humanSize(apk.length())
                + "\nПуть: " + apk.getAbsolutePath()
                + (silent ? "\n\nВ настройках включена тихая установка через root — «Установить» попробует установить APK без участия пользователя."
                : "");
        new AlertDialog.Builder(act)
                .setTitle(apk.getName())
                .setMessage(message)
                .setPositiveButton("Установить", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int which) {
                        installFromList(apk, silent);
                    }
                })
                .setNeutralButton("Удалить", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int which) {
                        if (apk.delete()) {
                            act.toastMsg("Файл удалён");
                        } else {
                            act.toastMsg("Не удалось удалить файл");
                        }
                    }
                })
                .setNegativeButton("Закрыть", null)
                .show();
    }

    private void installFromList(final File apk, final boolean silent) {
        if (!silent) {
            try {
                startInstallIntent(apk);
            } catch (Throwable t) {
                act.toastMsg("Не удалось открыть установщик: " + t);
            }
            return;
        }
        act.toastMsg("Тихая установка через root…");
        new Thread(new Runnable() {
            public void run() {
                final String output = runRootInstall(apk);
                final boolean ok = output.contains("Success");
                act.runOnUiThread(new Runnable() {
                    public void run() {
                        if (ok) {
                            act.toastMsg("Установлено");
                        } else {
                            new AlertDialog.Builder(act)
                                    .setTitle("Тихая установка не удалась")
                                    .setMessage(prettyRootError(output))
                                    .setPositiveButton("Открыть установщик", new DialogInterface.OnClickListener() {
                                        public void onClick(DialogInterface d, int which) {
                                            try {
                                                startInstallIntent(apk);
                                            } catch (Throwable t) {
                                                Toast.makeText(act, "Не удалось открыть установщик: " + t, Toast.LENGTH_LONG).show();
                                            }
                                        }
                                    })
                                    .setNegativeButton("Закрыть", null)
                                    .show();
                        }
                    }
                });
            }
        }, "soap-root-install").start();
    }
}

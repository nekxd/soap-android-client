package su.ynd.soap;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.DialogInterface;
import android.content.res.AssetManager;
import android.os.Build;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.util.Locale;
import java.util.TimeZone;

/**
 * РќРµРѕР±СЏР·Р°С‚РµР»СЊРЅР°СЏ РёРЅС‚РµРіСЂР°С†РёСЏ zapret2 (https://github.com/bol-van/zapret2, GPLv2)
 * РґР»СЏ РїРѕР»СЊР·РѕРІР°С‚РµР»РµР№ РІ Р Р¤: РѕР±С…РѕРґ DPI РґР»СЏ С‚СЂР°С„РёРєР° СЃР°РјРѕРіРѕ РїСЂРёР»РѕР¶РµРЅРёСЏ.
 *
 * Р’ APK Р»РµР¶Р°С‚ РіРѕС‚РѕРІС‹Рµ Р±РёРЅР°СЂРЅРёРєРё nfqws2 РёР· СЂРµР»РёР·Р° v1.0.9 (armv7, arm64, x86,
 * x86_64) Рё Lua-СЃРєСЂРёРїС‚С‹ СЃС‚СЂР°С‚РµРіРёР№. Р Р°Р±РѕС‚Р°РµС‚ С‚РѕР»СЊРєРѕ РїСЂРё РЅР°Р»РёС‡РёРё root (su) Рё
 * РїРѕРґРґРµСЂР¶РєРё NFQUEUE РІ iptables. РўСЂР°С„РёРє РґСЂСѓРіРёС… РїСЂРёР»РѕР¶РµРЅРёР№ РЅРµ Р·Р°С‚СЂР°РіРёРІР°РµС‚СЃСЏ:
 * РїСЂР°РІРёР»Р° iptables СЃС‚Р°РІСЏС‚СЃСЏ СЃ -m owner --uid-owner UID РїСЂРёР»РѕР¶РµРЅРёСЏ.
 */
final class ZapretManager {
    private static final String VERSION = "v1.0.9";

    private static final String[] RU_ZONES = {
        "Europe/Kaliningrad", "Europe/Moscow", "Europe/Simferopol",
        "Europe/Volgograd", "Europe/Saratov", "Europe/Astrakhan",
        "Europe/Ulyanovsk", "Europe/Samara", "Asia/Yekaterinburg",
        "Asia/Omsk", "Asia/Novosibirsk", "Asia/Barnaul", "Asia/Tomsk",
        "Asia/Novokuznetsk", "Asia/Krasnoyarsk", "Asia/Irkutsk",
        "Asia/Chita", "Asia/Yakutsk", "Asia/Khandyga", "Asia/Vladivostok",
        "Asia/Ust-Nera", "Asia/Magadan", "Asia/Sakhalin",
        "Asia/Srednekolymsk", "Asia/Kamchatka", "Asia/Anadyr"
    };

    private ZapretManager() {
    }

    /** ABI, РґР»СЏ РєРѕС‚РѕСЂРѕРіРѕ РµСЃС‚СЊ Р±РёРЅР°СЂРЅРёРє nfqws2, Р»РёР±Рѕ РїСѓСЃС‚Р°СЏ СЃС‚СЂРѕРєР°. */
    static String currentAbi() {
        String abi = "";
        try {
            abi = Build.CPU_ABI == null ? "" : Build.CPU_ABI;
            if (!hasBinary(abi)) {
                String second = "";
                try {
                    second = Build.CPU_ABI2 == null ? "" : Build.CPU_ABI2;
                } catch (Throwable ignored) {
                }
                if (hasBinary(second)) {
                    abi = second;
                }
            }
        } catch (Throwable ignored) {
        }
        return abi;
    }

    private static boolean hasBinary(String abi) {
        return "armeabi-v7a".equals(abi) || "arm64-v8a".equals(abi)
                || "x86".equals(abi) || "x86_64".equals(abi);
    }

    /** РџРѕР»СЊР·РѕРІР°С‚РµР»СЊ РЅР°С…РѕРґРёС‚СЃСЏ РІ Р Р¤ (Р»РѕРєР°Р»СЊ РёР»Рё С‡Р°СЃРѕРІРѕР№ РїРѕСЏСЃ). */
    static boolean isRuRegion() {
        Locale locale = Locale.getDefault();
        if (locale != null && "RU".equalsIgnoreCase(locale.getCountry())) {
            return true;
        }
        String zone = TimeZone.getDefault().getID();
        for (String ruZone : RU_ZONES) {
            if (ruZone.equals(zone)) {
                return true;
            }
        }
        return false;
    }

    /** РџРѕРєР°Р·С‹РІР°С‚СЊ Р»Рё РїСѓРЅРєС‚ zapret2 РІ РјРµРЅСЋ (С‚РѕР»СЊРєРѕ РґР»СЏ Р Р¤). */
    static boolean shouldOffer(Context context) {
        return isRuRegion();
    }

    /** Р”РёР°Р»РѕРі СЃ РїРѕСЏСЃРЅРµРЅРёРµРј РѕРіСЂР°РЅРёС‡РµРЅРёР№ Рё РєРЅРѕРїРєР°РјРё Р·Р°РїСѓСЃРєР°/РѕСЃС‚Р°РЅРѕРІРєРё. */
    static void showDialog(final Activity activity) {
        final String abi = currentAbi();
        final boolean binaryOk = hasBinary(abi);

        StringBuilder message = new StringBuilder();
        message.append("Р’СЃС‚СЂРѕРµРЅ zapret2 ").append(VERSION)
                .append(" (GPLv2, github.com/bol-van/zapret2).\n\n")
                .append("РћР±С…РѕРґ DPI СЂР°Р±РѕС‚Р°РµС‚ С‚РѕР»СЊРєРѕ РїСЂРё РЅР°Р»РёС‡РёРё root (su) Рё РїРѕРґРґРµСЂР¶РєРё NFQUEUE РІ iptables. ")
                .append("Р’ NFQUEUE РїРµСЂРµРЅР°РїСЂР°РІР»СЏРµС‚СЃСЏ С‚РѕР»СЊРєРѕ С‚СЂР°С„РёРє СЃР°РјРѕРіРѕ РїСЂРёР»РѕР¶РµРЅРёСЏ Soap Holo ")
                .append("(TCP 80/443 Рё UDP 443), РґСЂСѓРіРёРµ РїСЂРѕРіСЂР°РјРјС‹ РЅРµ Р·Р°С‚СЂР°РіРёРІР°СЋС‚СЃСЏ.\n\n");
        if (abi.length() == 0) {
            message.append("РќРµ СѓРґР°Р»РѕСЃСЊ РѕРїСЂРµРґРµР»РёС‚СЊ ABI СѓСЃС‚СЂРѕР№СЃС‚РІР°.");
        } else if (!binaryOk) {
            message.append("Р”Р»СЏ РІР°С€РµРіРѕ ABI (").append(abi)
                    .append(") РіРѕС‚РѕРІРѕРіРѕ Р±РёРЅР°СЂРЅРёРєР° nfqws2 РІ СЂРµР»РёР·Рµ РЅРµС‚ вЂ” РѕР±С…РѕРґ DPI РЅРµРґРѕСЃС‚СѓРїРµРЅ.");
        } else {
            message.append("Р‘РёРЅР°СЂРЅРёРє РґР»СЏ ABI: ").append(abi)
                    .append(". РќР° Android 5.0+ Рё СЂСѓС‚РёСЂРѕРІР°РЅРЅС‹С… СѓСЃС‚СЂРѕР№СЃС‚РІР°С… Р·Р°РїСѓСЃРє РІС‹РїРѕР»РЅСЏРµС‚СЃСЏ ")
                    .append("СЃРєСЂРёРїС‚РѕРј С‡РµСЂРµР· su; РЅР° СЃС‚Р°СЂС‹С… РїСЂРѕС€РёРІРєР°С… (РІРєР»СЋС‡Р°СЏ Android 2.3) ")
                    .append("Р±РёРЅР°СЂРЅРёРє РјРѕР¶РµС‚ РЅРµ Р·Р°РїСѓСЃС‚РёС‚СЊСЃСЏ.\n\n")
                    .append("РСЃРїРѕР»СЊР·СѓР№С‚Рµ РЅР° СЃРІРѕР№ СЂРёСЃРє: РїСЂРё РѕС€РёР±РєРµ РІ РїСЂР°РІРёР»Р°С… iptables ")
                    .append("СЃРµС‚РµРІС‹Рµ Р·Р°РїСЂРѕСЃС‹ РїСЂРёР»РѕР¶РµРЅРёСЏ РјРѕРіСѓС‚ РїРµСЂРµСЃС‚Р°С‚СЊ РїСЂРѕС…РѕРґРёС‚СЊ.");
        }

        AlertDialog.Builder builder = new AlertDialog.Builder(activity);
        builder.setTitle("zapret2 вЂ” РѕР±С…РѕРґ DPI");
        builder.setMessage(message.toString());
        if (binaryOk) {
            builder.setPositiveButton("Р’РєР»СЋС‡РёС‚СЊ", new DialogInterface.OnClickListener() {
                public void onClick(DialogInterface dialog, int which) {
                    runAsync(activity, true);
                }
            });
            builder.setNeutralButton("Р’С‹РєР»СЋС‡РёС‚СЊ", new DialogInterface.OnClickListener() {
                public void onClick(DialogInterface dialog, int which) {
                    runAsync(activity, false);
                }
            });
        }
        builder.setNegativeButton("Р—Р°РєСЂС‹С‚СЊ", null);
        builder.show();
    }

    private static void runAsync(final Activity activity, final boolean enable) {
        final Context app = activity.getApplicationContext();
        Thread worker = new Thread(new Runnable() {
            public void run() {
                String result;
                try {
                    result = enable ? start(app) : stop(app);
                } catch (Throwable t) {
                    result = "РћС€РёР±РєР° zapret2: " + t;
                }
                final String text = result;
                activity.runOnUiThread(new Runnable() {
                    public void run() {
                        if (activity.isFinishing()) {
                            return;
                        }
                        new AlertDialog.Builder(activity)
                                .setTitle("zapret2 " + VERSION)
                                .setMessage(text)
                                .setPositiveButton("Р—Р°РєСЂС‹С‚СЊ", null)
                                .show();
                    }
                });
            }
        }, "zapret2-control");
        worker.start();
    }

    private static String start(Context context) throws Exception {
        String abi = currentAbi();
        if (!hasBinary(abi)) {
            return "Р”Р»СЏ ABI \"" + abi + "\" Р±РёРЅР°СЂРЅРёРє nfqws2 РЅРµ РІСЃС‚СЂРѕРµРЅ.";
        }
        File dir = prepare(context, abi);
        String output = runSu(new File(dir, "run.sh"), "start");
        if (output.length() == 0) {
            output = "РљРѕРјР°РЅРґР° РІС‹РїРѕР»РЅРµРЅР°, РЅРѕ su РЅРµ РІРµСЂРЅСѓР» РІС‹РІРѕРґР°.";
        }
        return output;
    }

    private static String stop(Context context) throws Exception {
        String abi = currentAbi();
        if (!hasBinary(abi)) {
            return "Р”Р»СЏ ABI \"" + abi + "\" Р±РёРЅР°СЂРЅРёРє nfqws2 РЅРµ РІСЃС‚СЂРѕРµРЅ.";
        }
        File dir = prepare(context, abi);
        String output = runSu(new File(dir, "run.sh"), "stop");
        if (output.length() == 0) {
            output = "zapret2 РѕСЃС‚Р°РЅРѕРІР»РµРЅ.";
        }
        return output;
    }

    /** Р Р°СЃРїР°РєРѕРІС‹РІР°РµС‚ nfqws2, Lua-СЃРєСЂРёРїС‚С‹ Рё РіРµРЅРµСЂРёСЂСѓРµС‚ run.sh РІ filesDir/zapret2. */
    private static File prepare(Context context, String abi) throws Exception {
        File dir = new File(context.getFilesDir(), "zapret2");
        File luaDir = new File(dir, "lua");
        if (!luaDir.exists() && !luaDir.mkdirs()) {
            throw new IllegalStateException("РЅРµ СѓРґР°Р»РѕСЃСЊ СЃРѕР·РґР°С‚СЊ " + luaDir);
        }

        AssetManager assets = context.getAssets();
        File binary = new File(dir, "nfqws2");
        copyAsset(assets, "zapret2/bin/" + abi + "/nfqws2", binary);
        copyAsset(assets, "zapret2/LICENSE.txt", new File(dir, "LICENSE.txt"));
        copyAsset(assets, "zapret2/config.default", new File(dir, "config.default"));

        String[] luaFiles = assets.list("zapret2/lua");
        if (luaFiles != null) {
            for (String name : luaFiles) {
                if (name.endsWith(".lua")) {
                    copyAsset(assets, "zapret2/lua/" + name, new File(luaDir, name));
                }
            }
        }
        chmod(binary, "700");

        File script = new File(dir, "run.sh");
        String text = buildScript(dir, android.os.Process.myUid());
        FileOutputStream fos = new FileOutputStream(script);
        try {
            fos.write(text.getBytes("UTF-8"));
        } finally {
            fos.close();
        }
        chmod(script, "700");
        return dir;
    }

    private static void copyAsset(AssetManager assets, String name, File target) throws Exception {
        InputStream in = assets.open(name);
        try {
            OutputStream out = new FileOutputStream(target);
            try {
                byte[] buf = new byte[16 * 1024];
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                }
            } finally {
                out.close();
            }
        } finally {
            in.close();
        }
    }

    private static void chmod(File file, String mode) {
        try {
            java.lang.Process p = Runtime.getRuntime().exec(new String[]{"chmod", mode, file.getAbsolutePath()});
            p.waitFor();
        } catch (Throwable ignored) {
        }
    }

    private static String buildScript(File dir, int uid) {
        String d = dir.getAbsolutePath().replace("\"", "\\\"");
        StringBuilder sb = new StringBuilder();
        sb.append("#!/system/bin/sh\n");
        sb.append("PATH=/system/bin:/system/xbin:/sbin:/vendor/bin:$PATH\n");
        sb.append("DIR=\"").append(d).append("\"\n");
        sb.append("APP_UID=").append(uid).append("\n");
        sb.append("QNUM=200\n");
        sb.append("MARK=0x40000000\n");
        sb.append("PIDFILE=\"$DIR/nfqws2.pid\"\n");
        sb.append("LOG=\"$DIR/zapret.log\"\n");
        sb.append("cleanup() {\n");
        sb.append("  iptables -D OUTPUT -p tcp -m owner --uid-owner $APP_UID -m mark ! --mark $MARK/$MARK -m multiport --dports 80,443 -j NFQUEUE --queue-num $QNUM --queue-bypass 2>/dev/null\n");
        sb.append("  iptables -D OUTPUT -p udp -m owner --uid-owner $APP_UID -m mark ! --mark $MARK/$MARK --dport 443 -j NFQUEUE --queue-num $QNUM --queue-bypass 2>/dev/null\n");
        sb.append("  if [ -f \"$PIDFILE\" ]; then\n");
        sb.append("    kill \"$(cat \"$PIDFILE\")\" 2>/dev/null\n");
        sb.append("    rm -f \"$PIDFILE\"\n");
        sb.append("  fi\n");
        sb.append("}\n");
        sb.append("case \"$1\" in\n");
        sb.append("stop)\n");
        sb.append("  cleanup\n");
        sb.append("  echo \"zapret2 РѕСЃС‚Р°РЅРѕРІР»РµРЅ: РїСЂР°РІРёР»Рѕ NFQUEUE РґР»СЏ UID $APP_UID СѓРґР°Р»РµРЅРѕ\"\n");
        sb.append("  exit 0\n");
        sb.append("  ;;\n");
        sb.append("start)\n");
        sb.append("  cleanup\n");
        sb.append("  cd \"$DIR\" || exit 1\n");
        sb.append("  chmod 700 \"$DIR/nfqws2\" 2>/dev/null\n");
        sb.append("  iptables -I OUTPUT -p tcp -m owner --uid-owner $APP_UID -m mark ! --mark $MARK/$MARK -m multiport --dports 80,443 -j NFQUEUE --queue-num $QNUM --queue-bypass || { echo \"iptables: РЅРµ СѓРґР°Р»РѕСЃСЊ РґРѕР±Р°РІРёС‚СЊ РїСЂР°РІРёР»Рѕ TCP (РЅСѓР¶РЅС‹ root Рё NFQUEUE)\"; exit 2; }\n");
        sb.append("  iptables -I OUTPUT -p udp -m owner --uid-owner $APP_UID -m mark ! --mark $MARK/$MARK --dport 443 -j NFQUEUE --queue-num $QNUM --queue-bypass || { echo \"iptables: РЅРµ СѓРґР°Р»РѕСЃСЊ РґРѕР±Р°РІРёС‚СЊ РїСЂР°РІРёР»Рѕ UDP\"; cleanup; exit 3; }\n");
        sb.append("  \"$DIR/nfqws2\" --qnum=$QNUM --debug=@\"$LOG\" \\\n");
        sb.append("    --lua-init=@\"$DIR/lua/zapret-lib.lua\" --lua-init=@\"$DIR/lua/zapret-antidpi.lua\" \\\n");
        sb.append("    --filter-tcp=80 --filter-l7=http --payload=http_req --lua-desync=fake:blob=fake_default_http:tcp_md5 --lua-desync=multisplit:pos=method+2 --new \\\n");
        sb.append("    --filter-tcp=443 --filter-l7=tls --payload=tls_client_hello --lua-desync=fake:blob=fake_default_tls:tcp_md5:tcp_seq=-10000 --lua-desync=multidisorder:pos=1,midsld --new \\\n");
        sb.append("    --filter-udp=443 --filter-l7=quic --payload=quic_initial --lua-desync=fake:blob=fake_default_quic:repeats=6 &\n");
        sb.append("  PID=$!\n");
        sb.append("  echo $PID > \"$PIDFILE\"\n");
        sb.append("  sleep 2\n");
        sb.append("  if kill -0 $PID 2>/dev/null; then\n");
        sb.append("    echo \"zapret2 Р·Р°РїСѓС‰РµРЅ (pid $PID).\\nРџСЂР°РІРёР»Рѕ NFQUEUE (РѕС‡РµСЂРµРґСЊ $QNUM) СѓСЃС‚Р°РЅРѕРІР»РµРЅРѕ РґР»СЏ UID $APP_UID.\\nР›РѕРі: $LOG\"\n");
        sb.append("  else\n");
        sb.append("    cleanup\n");
        sb.append("    echo \"nfqws2 РЅРµ Р·Р°РїСѓСЃС‚РёР»СЃСЏ. РџРѕСЃР»РµРґРЅРёРµ СЃС‚СЂРѕРєРё Р»РѕРіР°:\"\n");
        sb.append("    tail -n 8 \"$LOG\" 2>/dev/null\n");
        sb.append("    exit 4\n");
        sb.append("  fi\n");
        sb.append("  ;;\n");
        sb.append("*) echo \"usage: run.sh start|stop\"; exit 64 ;;\n");
        sb.append("esac\n");
        return sb.toString();
    }

    /** Р—Р°РїСѓСЃРєР°РµС‚ `su -c sh run.sh <action>` СЃ С‚Р°Р№РјР°СѓС‚РѕРј Рё РІРѕР·РІСЂР°С‰Р°РµС‚ РІС‹РІРѕРґ. */
    private static String runSu(File script, String action) throws Exception {
        ProcessBuilder pb = new ProcessBuilder("su", "-c",
                "sh \"" + script.getAbsolutePath() + "\" " + action);
        pb.redirectErrorStream(true);
        final java.lang.Process process = pb.start();

        final StringBuilder output = new StringBuilder();
        Thread reader = new Thread(new Runnable() {
            public void run() {
                try {
                    BufferedReader br = new BufferedReader(new InputStreamReader(process.getInputStream(), "UTF-8"));
                    String line;
                    while ((line = br.readLine()) != null) {
                        if (output.length() > 0) {
                            output.append('\n');
                        }
                        output.append(line);
                    }
                } catch (Throwable ignored) {
                }
            }
        }, "zapret2-reader");
        reader.setDaemon(true);
        reader.start();

        Thread killer = new Thread(new Runnable() {
            public void run() {
                try {
                    Thread.sleep(25000);
                    process.destroy();
                } catch (InterruptedException ignored) {
                }
            }
        }, "zapret2-watchdog");
        killer.setDaemon(true);
        killer.start();

        process.waitFor();
        killer.interrupt();
        reader.join(1000);
        String text;
        synchronized (output) {
            text = output.toString();
        }
        return text.trim();
    }
}


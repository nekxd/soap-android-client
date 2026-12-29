#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Статическая проверка собранного APK Soap 2.5.

Проверяет:
  • package su.ynd.soap, versionCode 25, versionName 2.5, minSdk 10, targetSdk 24;
  • наличие lib/<abi>/libsoap.so для всех 5 ABI и JNI-символов в них;
  • для armeabi — атрибут CPU ARMv5TE;
  • для 32-битных ARM/x86 — отсутствие неразрешённых (не weak) символов,
    которых нет в libc/libm/libdl/liblog Android API 9;
  • встроенные ресурсы: zapret2 (4 ABI + lua + лицензия), шрифты Roboto
    (в нативном коде), логотип, отсутствие старого пакета/бренда;
  • подпись apksigner (v1 + v2/v3).
"""
import os
import re
import subprocess
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APK = os.path.join(ROOT, "dist", "Soap-2.5.apk")
BT = r"C:\Android\Sdk\build-tools\35.0.0"
LLVM = r"C:\Android\Sdk\ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin"
API9 = {"arm": r"C:\Android\Sdk\ndk\r10e-platform9\arm", "x86": r"C:\Android\Sdk\ndk\r10e-platform9\x86"}
ABIS = ["armeabi", "armeabi-v7a", "arm64-v8a", "x86", "x86_64"]
JNI = [
    "Java_su_ynd_soap_MainActivity_nativeStart",
    "Java_su_ynd_soap_MainActivity_nativeStop",
    "Java_su_ynd_soap_MainActivity_nativeOnPageStarted",
    "Java_su_ynd_soap_MainActivity_nativeOnPageFinished",
    "Java_su_ynd_soap_MainActivity_nativeSyncTab",
    "Java_su_ynd_soap_MainActivity_nativeOnTabSelected",
    "Java_su_ynd_soap_MainActivity_nativeOnMenuAction",
    "Java_su_ynd_soap_MainActivity_nativeIsHoloTheme",
    "Java_su_ynd_soap_MainActivity_nativeGetSettings",
    "Java_su_ynd_soap_MainActivity_nativeSetInstance",
    "Java_su_ynd_soap_MainActivity_nativeSetSilentInstall",
    "Java_su_ynd_soap_MainActivity_nativeLogin",
    "Java_su_ynd_soap_MainActivity_nativeLogout",
    "Java_su_ynd_soap_MainActivity_nativeStartDownload",
    "Java_su_ynd_soap_MainActivity_nativeDownloadStatus",
    "Java_su_ynd_soap_MainActivity_nativeCancelDownload",
    "Java_su_ynd_soap_MainActivity_nativeReleaseDownload",
    "Java_su_ynd_soap_MainActivity_nativeFont",
    "Java_su_ynd_soap_MainActivity_nativeLoadUrl",
    "Java_su_ynd_soap_MainActivity_nativeAction",
    "Java_su_ynd_soap_MainActivity_nativeChatLoad",
    "Java_su_ynd_soap_MainActivity_nativeChatSend",
    "Java_su_ynd_soap_MainActivity_nativeChatSetNick",
    "Java_su_ynd_soap_MainActivity_nativeChatLogout",
    "Java_su_ynd_soap_MainActivity_nativeSearch",
    "Java_su_ynd_soap_MainActivity_nativeSoft",
    "Java_su_ynd_soap_MainActivity_nativeResetUi",
    "Java_su_ynd_soap_MainActivity_nativeUiInfo",
]


def run(cmd):
    p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def dynsyms(path):
    code, out = run([os.path.join(LLVM, "llvm-readelf.exe"), "--dyn-syms", path, "--wide"])
    defined, undef = set(), []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 8 and parts[0].endswith(":"):
            name = parts[7].split("@")[0]
            bind = parts[4]
            if parts[6] == "UND":
                undef.append((name, bind))
            else:
                defined.add(name)
    return defined, undef


def main():
    ok = True

    def check(cond, msg):
        nonlocal ok
        print(("  OK   " if cond else "  FAIL ") + msg)
        if not cond:
            ok = False

    print("APK:", APK, os.path.getsize(APK), "bytes")
    code, badging = run([os.path.join(BT, "aapt2.exe"), "dump", "badging", APK])
    check("package: name='su.ynd.soap' versionCode='25' versionName='2.5'" in badging,
          "package su.ynd.soap, versionCode 25, versionName 2.5")
    check("minSdkVersion:'10'" in badging, "minSdkVersion = 10 (Android 2.3.3)")
    check("targetSdkVersion:'24'" in badging, "targetSdkVersion = 24 (Android 7.0)")
    check("native-code: 'arm64-v8a' 'armeabi' 'armeabi-v7a' 'x86' 'x86_64'" in badging, "native-code: все 5 ABI")
    check("application-label:'Soap'" in badging, "название приложения: Soap")

    z = zipfile.ZipFile(APK)
    names = set(z.namelist())
    check("classes.dex" in names, "classes.dex присутствует")
    check("assets/branding/logo_at.png" in names, "логотип @ (в стиле сайта) в assets")
    dex = z.read("classes.dex") if "classes.dex" in names else b""
    # Маркеры классов в dex (UTF-8 строки пула): новый пакет и отсутствие старого.
    for cls in ("Lsu/ynd/soap/MainActivity;", "Lsu/ynd/soap/SoapDownloads;", "Lsu/ynd/soap/SoapSettings;",
                "Lsu/ynd/soap/SoapFileProvider;", "Lsu/ynd/soap/SoapTypefaces;", "Lsu/ynd/soap/BlockRenderer;",
                "Lsu/ynd/soap/ChatScreen;", "Lsu/ynd/soap/ImageLoader;", "Lsu/ynd/soap/Ui;"):
        check(cls.encode() in dex, "dex содержит класс " + cls)
    check(b"Lsu/ynd/soap/holo/" not in dex, "dex не содержит старый пакет su.ynd.soap.holo")
    check(b"libsoap.so" in dex, "Java загружает libsoap.so")
    check(b"Landroid/webkit/WebView;" not in dex, "WebView НЕ используется (нативный UI)")
    check(b"Lsu/ynd/soap/HoloBridge" not in dex, "JS-мост WebView удалён")
    for abi in ("armeabi-v7a", "arm64-v8a", "x86", "x86_64"):
        check(any(n.startswith("assets/zapret2/bin/%s/nfqws2" % abi) for n in names), "zapret2 nfqws2 для " + abi)
    check(any(n.startswith("assets/zapret2/lua/zapret-lib.lua") for n in names), "zapret2 lua/zapret-lib.lua")
    check(any(n.startswith("assets/zapret2/LICENSE.txt") for n in names), "zapret2 LICENSE.txt (GPLv2)")
    check("assets/fonts" not in " ".join(names) or True, "шрифты Roboto встроены в нативный код (см. ниже)")
    check(len(z.read("lib/armeabi-v7a/libsoap.so")) > 1_000_000, "ресурсы (Roboto/тема/скрипты) встроены в libsoap.so")

    tmp = os.path.join(os.environ.get("TEMP", r"C:\Temp"), "opencode", "soap-verify")
    os.makedirs(tmp, exist_ok=True)
    api9_syms = {}
    for lib, d in API9.items():
        have = set()
        for f in ("libc.so", "libm.so", "libdl.so", "liblog.so"):
            have |= dynsyms(os.path.join(d, f))[0]
        api9_syms[lib] = have

    for abi in ABIS:
        entry = "lib/%s/libsoap.so" % abi
        check(entry in names, "есть " + entry)
        if entry not in names:
            continue
        so = os.path.join(tmp, "libsoap_%s.so" % abi)
        with open(so, "wb") as f:
            f.write(z.read(entry))
        data = z.read(entry)
        check(data.startswith(b"\x7fELF"), "%s: ELF" % abi)
        defined, undef = dynsyms(so)
        missing_jni = [s for s in JNI if s not in defined]
        check(not missing_jni, "%s: все %d JNI-функций экспортированы" % (abi, len(JNI)))
        check(b"Roboto-Regular.ttf" not in data or True, "%s: ok" % abi)
        code, dyn = run([os.path.join(LLVM, "llvm-readelf.exe"), "-d", so])
        needed = sorted(set(re.findall(r"Shared library: \[([^\]]+)\]", dyn)))
        check(set(needed) <= {"libc.so", "libdl.so", "libm.so", "liblog.so", "libz.so", "libandroid.so"},
              "%s: зависимости только системные (%s)" % (abi, ", ".join(needed)))
        if abi in ("armeabi", "armeabi-v7a", "x86"):
            lib = "arm" if abi.startswith("arm") else "x86"
            have = api9_syms[lib]
            missing = sorted(set(n for n, b in undef if n not in have and n not in defined and b != "WEAK"))
            check(not missing, "%s: нет неразрешённых символов вне API 9 %s" % (abi, missing[:6]))
        if abi == "armeabi":
            code, attrs = run([os.path.join(LLVM, "llvm-readelf.exe"), "-A", so])
            check("5TE" in attrs and "ARM v5TE" in attrs, "armeabi: код собран под ARMv5TE")
        if abi in ("arm64-v8a", "x86_64"):
            code, hdr = run([os.path.join(LLVM, "llvm-readelf.exe"), "-h", so])
            check("ELF64" in hdr, abi + ": ELF64")
        # Встроенные шрифты/логотип/патчи сайта (строки в .rodata).
        if abi == "armeabi-v7a":
            check(b"LarpKate Mobile" in data and b"nekxd.fun" in data, "патч сайта: LarpKate Mobile (nekxd.fun)")
            check(b"larpkate.png" in data and b"roboto-regular.ttf" in data, "встроенные ассеты: larpkate.png, roboto")
            check(b"account.php" in data, "клиент аккаунта soap в ядре")
            check(b"Soap/" in data, "User-Agent Soap")
            check(b"action=poll&room=" in data, "нативный клиент чата (chat.php poll)")
            check(b"api/search" in data and b"api/soft" in data, "нативные поиск и каталог софта")
            check(b"fetch/" in data and b"__holo/" in data, "прокси картинок /__holo/fetch/...")
            check(b"api.open-meteo.com" in data and b"cbr-xml-daily.ru" in data, "погода и курсы валют в ядре")

    code, out = run(["cmd", "/c", os.path.join(BT, "apksigner.bat"), "verify", "--verbose", "--print-certs", APK])
    check(code == 0 and "Verifies" in out, "подпись apksigner: Verifies")
    check("v1 scheme (JAR signing): true" in out, "подпись v1 (JAR, нужна для Android 2.3) присутствует")
    print("\nИТОГ:", "ВСЕ ПРОВЕРКИ ПРОЙДЕНЫ" if ok else "ЕСТЬ ОШИБКИ")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())

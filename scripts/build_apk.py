#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Сборка Soap APK без Gradle: cargo + aapt2 + javac + d8 + zipalign + apksigner.

Использование:
    python scripts/build_apk.py                  # полная сборка (5 ABI + APK)
    python scripts/build_apk.py --skip-native    # пересобрать только Java/ресурсы
    python scripts/build_apk.py --skip-css       # не перегенерировать holo.css

Все промежуточные файлы кладутся в ASCII-путь (%TEMP%/opencode/soap-build),
потому что clang/lld и aapt2 на Windows не понимают кириллицу в путях.
"""
import argparse
import os
import shutil
import subprocess
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SDK = r"C:\Android\Sdk"
BUILD_TOOLS = os.path.join(SDK, "build-tools", "35.0.0")
ANDROID_JAR = os.path.join(SDK, "platforms", "android-35", "android.jar")
NDK = os.path.join(SDK, "ndk", "27.2.12479018")
LLVM_BIN = os.path.join(NDK, "toolchains", "llvm", "prebuilt", "windows-x86_64", "bin")
SYSROOT_LIB = os.path.join(NDK, "toolchains", "llvm", "prebuilt", "windows-x86_64", "sysroot", "usr", "lib")
TOOLCHAINS = os.path.join(ROOT, "scripts", "toolchains")
STAGING = os.path.join(os.environ.get("TEMP", r"C:\Temp"), "opencode", "soap-build")
CARGO_TARGET = os.path.join(os.environ.get("TEMP", r"C:\Temp"), "opencode", "soap-target")
DIST = os.path.join(ROOT, "dist")
VERSION = "2.5"
VERSION_CODE = "25"
LIB_NAME = "libsoap.so"
ANDROID = os.path.join(ROOT, "android")
ABIS = ("armeabi", "armeabi-v7a", "arm64-v8a", "x86", "x86_64")

# (rust triple, android abi, features, wrapper, extra CFLAGS)
TARGETS = [
    ("arm-linux-androideabi", "armeabi", ["--no-default-features", "--features", "tls-rustcrypto"], "armv5-clang.cmd", ""),
    ("armv7-linux-androideabi", "armeabi-v7a", [], "armv7-clang.cmd",
     "-march=armv7-a -mthumb -mfpu=vfpv3-d16 -mfloat-abi=softfp"),
    ("aarch64-linux-android", "arm64-v8a", [], "aarch64-clang.cmd", ""),
    ("i686-linux-android", "x86", [], "i686-clang.cmd", ""),
    ("x86_64-linux-android", "x86_64", [], "x86_64-clang.cmd", ""),
]


def log(msg):
    print(msg, flush=True)


def run(cmd, env=None, cwd=None, check=True, quiet=False):
    full_env = os.environ.copy()
    full_env.setdefault("CARGO_TERM_COLOR", "never")
    full_env["PYTHONIOENCODING"] = "utf-8"
    if env:
        full_env.update(env)
    proc = subprocess.run(cmd, env=full_env, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = proc.stdout.decode("utf-8", "replace")
    if proc.returncode != 0 and check:
        log("КОМАНДА НЕ ВЫПОЛНЕНА: " + " ".join(cmd))
        log(out[-6000:])
        raise SystemExit(proc.returncode)
    if not quiet and out.strip():
        tail = out.strip().splitlines()[-4:]
        for line in tail:
            log("   " + line)
    return proc.returncode, out


def check_environment():
    for path in (ANDROID_JAR, os.path.join(BUILD_TOOLS, "aapt2.exe"),
                 os.path.join(BUILD_TOOLS, "d8.bat"), os.path.join(BUILD_TOOLS, "zipalign.exe"),
                 os.path.join(BUILD_TOOLS, "apksigner.bat")):
        if not os.path.exists(path):
            raise SystemExit("Не найден инструмент: " + path)
    for triple in ("arm-linux-androideabi", "i686-linux-android"):
        api_dir = os.path.join(SYSROOT_LIB, triple, "9")
        if not os.path.isdir(api_dir) or not os.path.exists(os.path.join(api_dir, "crtbegin_so.o")):
            raise SystemExit(
                "В sysroot NDK нет библиотек API 9 для %s (%s).\n"
                "Скопируйте platforms/android-9/arch-{arm,x86}/usr/lib из NDK r10e в эту папку." % (triple, api_dir))
    for need in ("assets/fonts/Roboto-Regular.ttf", "assets/branding/logo_at.png", "assets/branding/larpkate.png",
                 "assets/holo/holo.css", "assets/holo/holo.js"):
        if not os.path.exists(os.path.join(ROOT, need)):
            raise SystemExit("Не найден обязательный ресурс: " + need)


def env_key(triple):
    return triple.replace("-", "_")


def build_native():
    env_common = {"CARGO_TARGET_DIR": CARGO_TARGET}
    for triple, abi, features, wrapper, cflags in TARGETS:
        log("== cargo build --release: %s (%s)" % (triple, abi))
        key = env_key(triple)
        env = dict(env_common)
        env["CC_" + key] = os.path.join(TOOLCHAINS, wrapper)
        env["AR_" + key] = os.path.join(LLVM_BIN, "llvm-ar.exe")
        env["CARGO_TARGET_%s_LINKER" % key.upper()] = os.path.join(TOOLCHAINS, wrapper)
        if cflags:
            env["CFLAGS_" + key] = cflags
        cmd = ["cargo", "build", "--release", "--lib", "--target", triple] + features
        run(cmd, env=env, cwd=ROOT)
        so_path = os.path.join(CARGO_TARGET, triple, "release", LIB_NAME)
        if not os.path.exists(so_path):
            raise SystemExit("Не найден результат сборки: " + so_path)
        dest_dir = os.path.join(STAGING, "lib", abi)
        os.makedirs(dest_dir, exist_ok=True)
        shutil.copyfile(so_path, os.path.join(dest_dir, LIB_NAME))
        log("   -> lib/%s/%s (%d КБ)" % (abi, LIB_NAME, os.path.getsize(so_path) // 1024))


def build_css():
    log("== генерация assets/holo/holo.css")
    run([sys.executable, os.path.join(ROOT, "scripts", "build_legacy_css.py")], cwd=ROOT)


def ensure_keystore():
    ks = os.path.join(ANDROID, "soap-holo.keystore")
    if not os.path.exists(ks):
        log("== создание отладочного ключа подписи (android/soap-holo.keystore)")
        run(["keytool", "-genkeypair", "-keystore", ks, "-storepass", "android",
             "-alias", "soapholo", "-keypass", "android", "-keyalg", "RSA", "-keysize", "2048",
             "-validity", "10000", "-dname", "CN=Soap, OU=Soap, O=Soap, L=Moscow, C=RU"], cwd=ROOT)
    return ks


def build_apk(skip_native):
    if os.path.isdir(STAGING):
        # сохраняем уже собранные .so при --skip-native
        keep_lib = None
        if skip_native and os.path.isdir(os.path.join(STAGING, "lib")):
            keep_lib = os.path.join(os.environ.get("TEMP", r"C:\Temp"), "opencode", "soap-lib-keep")
            if os.path.isdir(keep_lib):
                shutil.rmtree(keep_lib)
            shutil.copytree(os.path.join(STAGING, "lib"), keep_lib)
        shutil.rmtree(STAGING)
        if keep_lib:
            shutil.copytree(keep_lib, os.path.join(STAGING, "lib"))
    os.makedirs(STAGING, exist_ok=True)

    if not skip_native:
        build_native()
    else:
        log("== нативные библиотеки берутся из предыдущей сборки")

    for abi in ABIS:
        if not os.path.exists(os.path.join(STAGING, "lib", abi, LIB_NAME)):
            raise SystemExit("Нет %s для ABI %s — запустите сборку без --skip-native" % (LIB_NAME, abi))

    # aapt2 на Windows не открывает каталоги с кириллицей, поэтому исходники
    # Android-проекта копируются в ASCII-путь внутри STAGING.
    src_root = os.path.join(STAGING, "src")
    log("== копирование android/ в ASCII-каталог сборки")
    shutil.copytree(os.path.join(ANDROID, "res"), os.path.join(src_root, "res"))
    shutil.copytree(os.path.join(ANDROID, "assets"), os.path.join(src_root, "assets"))
    shutil.copytree(os.path.join(ANDROID, "java"), os.path.join(src_root, "java"))
    shutil.copyfile(os.path.join(ANDROID, "AndroidManifest.xml"), os.path.join(src_root, "AndroidManifest.xml"))
    # Логотип @ для нативного интерфейса (Java читает assets/branding/logo_at.png).
    brand_dst = os.path.join(src_root, "assets", "branding")
    os.makedirs(brand_dst, exist_ok=True)
    shutil.copyfile(os.path.join(ROOT, "assets", "branding", "logo_at.png"),
                    os.path.join(brand_dst, "logo_at.png"))

    # 1. Ресурсы
    log("== aapt2 compile")
    res_zip = os.path.join(STAGING, "res.zip")
    run([os.path.join(BUILD_TOOLS, "aapt2.exe"), "compile", "--dir", os.path.join(src_root, "res"), "-o", res_zip], cwd=ROOT)

    # 2. Связывание ресурсов + манифест + assets
    log("== aapt2 link")
    gen_dir = os.path.join(STAGING, "gen")
    base_apk = os.path.join(STAGING, "base.apk")
    os.makedirs(gen_dir, exist_ok=True)
    run([os.path.join(BUILD_TOOLS, "aapt2.exe"), "link", "-o", base_apk,
         "-I", ANDROID_JAR, "--manifest", os.path.join(src_root, "AndroidManifest.xml"),
         "-R", res_zip, "--java", gen_dir,
         "-A", os.path.join(src_root, "assets"),
         "--min-sdk-version", "10", "--target-sdk-version", "24",
         "--version-code", VERSION_CODE, "--version-name", VERSION,
         "--auto-add-overlay"], cwd=ROOT)

    # 3. Java -> .class
    log("== javac")
    java_dir = os.path.join(src_root, "java")
    sources = []
    for root_dir, _dirs, files in os.walk(java_dir):
        for f in files:
            if f.endswith(".java"):
                sources.append(os.path.join(root_dir, f))
    for root_dir, _dirs, files in os.walk(gen_dir):
        for f in files:
            if f.endswith(".java"):
                sources.append(os.path.join(root_dir, f))
    classes_dir = os.path.join(STAGING, "classes")
    os.makedirs(classes_dir, exist_ok=True)
    run(["javac", "-encoding", "UTF-8", "-source", "8", "-target", "8", "-Xlint:-options",
         "-bootclasspath", ANDROID_JAR, "-d", classes_dir] + sources, cwd=ROOT)

    # 4. .class -> classes.dex
    log("== d8")
    dex_dir = os.path.join(STAGING, "dex")
    os.makedirs(dex_dir, exist_ok=True)
    # На Windows d8.bat не переваривает длинный список .class (лимит cmd.exe
    # ~8 КБ), поэтому упаковываем классы в classes.jar и передаём один файл.
    classes_jar = os.path.join(STAGING, "classes.jar")
    with zipfile.ZipFile(classes_jar, "w", zipfile.ZIP_DEFLATED) as zf:
        for root_dir, _dirs, files in os.walk(classes_dir):
            for f in files:
                if f.endswith(".class"):
                    full = os.path.join(root_dir, f)
                    zf.write(full, os.path.relpath(full, classes_dir).replace("\\", "/"))
    d8_cmd = ["cmd", "/c", os.path.join(BUILD_TOOLS, "d8.bat"), "--release", "--min-api", "10",
              "--lib", ANDROID_JAR, "--output", dex_dir, classes_jar]
    run(d8_cmd, cwd=ROOT)
    dex_path = os.path.join(dex_dir, "classes.dex")
    if not os.path.exists(dex_path):
        raise SystemExit("d8 не создал classes.dex")

    # 5. Упаковка APK: base + classes.dex + lib/<abi>/libsoap.so
    log("== упаковка APK")
    unaligned = os.path.join(STAGING, "unaligned.apk")
    shutil.copyfile(base_apk, unaligned)
    with zipfile.ZipFile(unaligned, "a", zipfile.ZIP_DEFLATED) as zf:
        zf.write(dex_path, "classes.dex")
        for abi in ABIS:
            so_path = os.path.join(STAGING, "lib", abi, LIB_NAME)
            zf.write(so_path, "lib/%s/%s" % (abi, LIB_NAME))

    # 6. zipalign
    log("== zipalign")
    aligned = os.path.join(STAGING, "aligned.apk")
    run([os.path.join(BUILD_TOOLS, "zipalign.exe"), "-f", "-p", "4", unaligned, aligned], cwd=ROOT)

    # 7. Подпись (в ASCII-путь; aapt2 плохо читает кириллицу)
    log("== apksigner")
    ks = ensure_keystore()
    os.makedirs(DIST, exist_ok=True)
    final_ascii = os.path.join(STAGING, "Soap-%s.apk" % VERSION)
    run(["cmd", "/c", os.path.join(BUILD_TOOLS, "apksigner.bat"), "sign",
         "--ks", ks, "--ks-key-alias", "soapholo", "--ks-pass", "pass:android", "--key-pass", "pass:android",
         "--min-sdk-version", "10", "--out", final_ascii, aligned], cwd=ROOT)

    # 8. Проверка
    log("== проверка подписи и манифеста")
    run(["cmd", "/c", os.path.join(BUILD_TOOLS, "apksigner.bat"), "verify", "--verbose", "--print-certs", final_ascii], cwd=ROOT)
    code, badging = run([os.path.join(BUILD_TOOLS, "aapt2.exe"), "dump", "badging", final_ascii], cwd=ROOT, quiet=True)
    for line in badging.splitlines():
        if line.startswith(("package:", "minSdkVersion:", "sdkVersion:", "targetSdkVersion:", "native-code:", "application-label:")):
            log("   " + line)
    out_apk = os.path.join(DIST, "Soap-%s.apk" % VERSION)
    shutil.copyfile(final_ascii, out_apk)
    # Убираем старый APK предыдущей версии, если он остался в dist.
    old = os.path.join(DIST, "SoapHolo-1.0.0.apk")
    if os.path.exists(old):
        os.remove(old)
    log("ГОТОВО: %s (%d МБ)" % (out_apk, os.path.getsize(out_apk) // (1024 * 1024)))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-native", action="store_true")
    parser.add_argument("--skip-css", action="store_true")
    args = parser.parse_args()
    check_environment()
    if not args.skip_css:
        build_css()
    build_apk(args.skip_native)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Публикация исходников Soap в GitHub (nekxd/soap-android-client) и релиза v2.5.

Токен берётся из переменной окружения GITHUB_TOKEN (в код не попадает).
Использование:
    python scripts/publish_github.py --dry-run     # показать, что будет загружено
    python scripts/publish_github.py               # залить исходники и создать релиз v2.5

Исходники загружаются через GitHub Contents API (по одному файлу), поэтому
git-история локального каталога не требуется. Большие APK/сборки исключены.
"""
import argparse
import base64
import json
import os
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OWNER = "nekxd"
REPO = "soap-android-client"
VERSION = "2.5"
TAG = "v2.5"

EXCLUDE_DIRS = {".git", "target", "dist", "_research", "_shots", "_dev", "node_modules", ".idea", ".vscode"}
EXCLUDE_EXT = {".apk", ".idsig", ".keystore", ".jks", ".exe", ".pdb", ".log", ".part"}
EXCLUDE_NAMES = {"Thumbs.db", ".DS_Store"}
MAX_FILE = 4 * 1024 * 1024


def collect():
    files = []
    for root, dirs, names in os.walk(ROOT):
        dirs[:] = [d for d in dirs if d not in EXCLUDE_DIRS]
        for name in names:
            if name in EXCLUDE_NAMES or os.path.splitext(name)[1].lower() in EXCLUDE_EXT:
                continue
            full = os.path.join(root, name)
            size = os.path.getsize(full)
            if size > MAX_FILE:
                print("  пропуск (слишком большой):", os.path.relpath(full, ROOT), size)
                continue
            files.append((os.path.relpath(full, ROOT).replace("\\", "/"), full))
    files.sort()
    return files


def api(token, method, path, data=None, raw=False):
    url = "https://api.github.com" + path
    body = None
    headers = {
        "Authorization": "Bearer " + token,
        "Accept": "application/vnd.github+json",
        "User-Agent": "soap-publish",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if data is not None:
        if isinstance(data, (bytes, bytearray)):
            body = data
            headers["Content-Type"] = "application/octet-stream"
        else:
            body = json.dumps(data).encode("utf-8")
            headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            payload = r.read()
            if raw:
                return r.status, payload
            return r.status, (json.loads(payload.decode("utf-8")) if payload else None)
    except urllib.error.HTTPError as e:
        text = e.read().decode("utf-8", "replace")
        return e.code, text


def put_contents(token, rel, content):
    quoted = urllib.parse.quote(rel)
    code, res = api(token, "GET", "/repos/%s/%s/contents/%s?ref=main" % (OWNER, REPO, quoted))
    sha = res.get("sha") if code == 200 and isinstance(res, dict) else None
    data = {
        "message": "Soap 2.5: " + rel,
        "content": base64.b64encode(content).decode("ascii"),
        "branch": "main",
    }
    if sha:
        data["sha"] = sha
    code, res = api(token, "PUT", "/repos/%s/%s/contents/%s" % (OWNER, REPO, quoted), data)
    return code, sha, res


def ensure_release(token):
    code, releases = api(token, "GET", "/repos/%s/%s/releases" % (OWNER, REPO))
    if code == 200 and isinstance(releases, list):
        for r in releases:
            if r.get("tag_name") == TAG:
                return r
    code, res = api(token, "POST", "/repos/%s/%s/releases" % (OWNER, REPO), {
        "tag_name": TAG,
        "target_commitish": "main",
        "name": "Soap 2.5 (нативный UI без WebView)",
        "body": release_body(),
        "draft": False,
        "prerelease": False,
    })
    if code not in (200, 201):
        print("Не удалось создать релиз:", code, res)
        return None
    return res


def release_body():
    return (
        "## Soap 2.5 — нативный UI без WebView\n\n"
        "- Пакет `su.ynd.soap`, версия 2.5 (versionCode 25), Android 2.3.3+ (minSdk 10), targetSdk 24\n"
        "- ABI в одном APK: armeabi, armeabi-v7a, arm64-v8a, x86, x86_64\n"
        "- **WebView убран**: нативный рендерер страниц (BlockRenderer), нативный чат (ChatScreen), нативный поиск и каталог «Софт»\n"
        "- **Починена установка APK**: Download/Soap (общая папка), проверка ZIP-магии, content:// на Android 7+, разрешение «неизвестные источники» на Android 8+, root-установка через /data/local/tmp и pm install\n"
        "- TLS-прокси в ядре (rustls + ring / rustls-rustcrypto), идея Krovatka / Wolfius\n"
        "- Иконка приложения — зелёная «soap for Android», логотип в приложении — оранжевый @ в стиле сайта, шрифт Roboto\n"
        "- Скачивание программ из «Софта» прямо в приложении (Rust-ядро: TLS, редиректы, прогресс, отмена)\n"
        "- Тихая установка APK через root (su + pm install) — переключатель в настройках\n"
        "- Настройки: своя инстанция soap (http/https) и вход в аккаунт soap\n"
        "- LarpKate Mobile (nekxd.fun) вместо LegacyVK, LunaStore убран, zapret2 для РФ\n\n"
        "APK подписан отладочным ключом. Перед установкой разрешите установку из неизвестных источников.\n"
    )


def upload_asset(token, release, path, name, content_type):
    upload_url = release["upload_url"].split("{")[0]
    url = upload_url + "?name=" + urllib.parse.quote(name)
    req = urllib.request.Request(url, data=open(path, "rb").read(), method="POST", headers={
        "Authorization": "Bearer " + token,
        "Accept": "application/vnd.github+json",
        "User-Agent": "soap-publish",
        "Content-Type": content_type,
    })
    try:
        with urllib.request.urlopen(req, timeout=300) as r:
            return r.status, json.loads(r.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", "replace")[:300]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--skip-files", action="store_true")
    parser.add_argument("--skip-release", action="store_true")
    args = parser.parse_args()

    files = collect()
    total = sum(os.path.getsize(f) for _, f in files)
    print("Файлов: %d, суммарно %.1f МБ" % (len(files), total / (1024 * 1024)))
    if args.dry_run:
        for rel, full in files:
            print("  %8d  %s" % (os.path.getsize(full), rel))
        return 0

    token = os.environ.get("GITHUB_TOKEN")
    if not token:
        print("Нет GITHUB_TOKEN в окружении")
        return 2

    if not args.skip_files:
        # Сначала README и .gitignore (репозиторий уже инициализирован).
        ordered = sorted(files, key=lambda x: (0 if x[0] in ("README.md", ".gitignore") else 1, x[0]))
        done = 0
        for rel, full in ordered:
            content = open(full, "rb").read()
            code, sha, res = put_contents(token, rel, content)
            if code not in (200, 201):
                print("ОШИБКА загрузки %s: %s %s" % (rel, code, str(res)[:200]))
                return 1
            done += 1
            if done % 15 == 0 or rel in ("README.md", ".gitignore"):
                print("  загружено %d/%d" % (done, len(ordered)))
        print("Исходники загружены: %d файлов" % done)

    if not args.skip_release:
        release = ensure_release(token)
        if not release:
            return 1
        print("Релиз:", release.get("html_url"))
        # Обновляем описание и заменяем APK (старый ассет удаляем).
        try:
            api(token, "PATCH", "/repos/%s/%s/releases/%s" % (OWNER, REPO, release["id"]), {
                "body": release_body(), "name": "Soap 2.5 (нативный UI без WebView)",
            })
            for a in release.get("assets", []):
                if a.get("name") == "Soap-2.5.apk":
                    api(token, "DELETE", "/repos/%s/%s/releases/assets/%s" % (OWNER, REPO, a["id"]))
        except Exception as e:
            print("Не удалось обновить описание/удалить старый APK:", e)
        apk = os.path.join(ROOT, "dist", "Soap-2.5.apk")
        code, res = upload_asset(token, release, apk, "Soap-2.5.apk", "application/vnd.android.package-archive")
        if code not in (200, 201):
            print("Не удалось загрузить APK:", code, res)
            return 1
        print("APK загружен:", res.get("browser_download_url"))
    return 0


if __name__ == "__main__":
    sys.exit(main())

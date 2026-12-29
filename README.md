# Soap

Нативный Android-клиент для **soap.ynd.su** с дизайном **Android Holo Dark** и ядром на **Rust**.
**Без WebView**: интерфейс собран из обычных Android-виджетов (TextView, EditText, Button, ImageView).

- **Готовый APK:** [`dist/Soap-2.5.apk`](dist/Soap-2.5.apk) (~9,5 МБ, подписан отладочным ключом)
- **Пакет:** `su.ynd.soap`, версия **2.5** (`versionCode 25`)
- **Минимальная ОС:** Android **2.3.3** (API 10, Gingerbread)
- **Целевая ОС:** Android **7.0** (API 24, Nougat) — `targetSdkVersion 24`
- **ABI в одном APK:** `armeabi`, `armeabi-v7a`, `arm64-v8a`, `x86`, `x86_64`
- **Подписи:** v1 (JAR — обязательна для Android 2.3) + v2 + v3
- **Для старых телефонов:** весь сетевой стек (TLS 1.2/1.3, HTTPS) — в Rust-ядре;
  на Android 2.3 системный TLS не используется вообще, потому что WebView в приложении нет.

> В окружении сборки не было Android-устройства/эмулятора: APK проверен статически
> (`scripts/verify_apk.py`), а ядро — на desktop-сборке того же Rust-кода (живой soap.ynd.su,
> разбор страниц в блоки, загрузка APK по https и http, чат/поиск/софт JSONP).
> Перед публикацией стоит проверить APK на реальных устройствах (особенно Android 2.3.3).

---

## Что нового в этой сборке (2.5, без WebView)

- **WebView полностью убран** (`android.webkit.WebView` не используется в dex). Вместо него:
  * **`BlockRenderer`** — нативный рендерер: Rust-ядро (`src/ui.rs`) парсит HTML страницы сайта
    в JSON-блоки (`begin/end`-карточки, абзацы со спанами, ссылки-действия, поля ввода, кнопки,
    картинки, вкладки, разделители) и переводит CSS-классы сайта в Holo-палитру;
  * **`ChatScreen`** — нативный чат (`/chat.php`: комнаты, сообщения, смайлы, ник, аккаунт,
    опрос каждые 2,5 с);
  * **`ImageLoader`** — картинки через локальный прокси `/__holo/fetch/<url>`;
  * нативные экраны главной (своя строка поиска; погода Open-Meteo, курсы cbr-xml-daily.ru,
    новости RSS Хабра подтягиваются ядром), поиска (`/api/search`), «Софта» (`/api/soft` +
    категории; OldMarket/OddMarket, без LunaStore), «О компании»/«Помощи»/других страниц,
    экран входа/регистрации.
- **Починена установка скачанных APK**:
  * файлы сохраняются в общую `/sdcard/Download/Soap` (на Android 6+ запрашивается
    `WRITE_EXTERNAL_STORAGE`), иначе — `/sdcard/Android/data/su.ynd.soap/files/Download/Soap`,
    иначе — приватная `files/downloads`; системный установщик Android 2.3–6 читает такие файлы;
  * перед установкой проверяется ZIP-магия (битый/HTML-ответ не откроется как APK);
  * Android 7+: `content://` через `SoapFileProvider` + `FLAG_GRANT_READ_URI_PERMISSION`;
  * Android 8+: проверка `canRequestPackageInstalls()` и переход на экран «Установка
    неизвестных приложений»;
  * тихая установка через root: `cp <apk> /data/local/tmp/soap_install.apk && chmod 644 … &&
    pm install -r -d …` — работает и там, где установщик не читает приватные файлы приложения.
- **TLS-прокси**: см. раздел ниже.
- Остальное из 2.5: название Soap, пакет `su.ynd.soap`, зелёная иконка приложения, логотип `@`
  в стиле сайта, Roboto, своя инстанция (http/https), вход в аккаунт soap, LarpKate Mobile
  (nekxd.fun) вместо LegacyVK, LunaStore убран, zapret2 для РФ, версия 2.5 / код 25.

---

## TLS-прокси (Krovatka / Wolfius)

[Krovatka](https://github.com/veselcraft/krovatka) (mbedTLS, Apache-2.0) и
[Wolfius](https://github.com/gohoski/Wolfius) (wolfSSL, GPL-3.0) — локальные MITM-прокси для
старых Android: они принимают от клиента устаревший TLS и сами открывают современный TLS 1.2/1.3
к настоящему серверу.

В Soap та же идея реализована **в ядре на Rust**: приложение не использует системный TLS —
локальный HTTP-прокси `127.0.0.1:<port>` (`src/proxy.rs`) принимает обычный HTTP от Java-экранов
и забирает страницы/API/картинки/APK по современному TLS через `rustls` (`src/tls.rs`):
`ring` для armv7/arm64/x86/x86_64 и чистый Rust `rustls-rustcrypto` для `armeabi` (ARMv5TE).
Поэтому на Android 2.3.3 работают и HTTPS-сайт, и загрузки, и внешние API (погода, курсы,
новости, иконки) без системного TLS и без root.

Системный MITM-прокси для **сторонних** приложений (установка CA в `/system/etc/security/cacerts`
через root, iptables REDIRECT 443 → локальный порт) в эту сборку не входит: для него нужен
TLS-сервер с поддержкой TLS 1.0 (mbedTLS/wolfSSL) и отдельная прошивка CA. Заготовка и план —
в `android/assets/mitm/README.txt`.

---

## Возможности

- Holo Dark интерфейс: шапка с логотипом `@` и названием, вкладки **Главная / Поиск / Чат / Софт**
  с оранжевым индикатором, Holo-прогресс, overflow-меню (⋮).
- Меню: Обновить, Настройки, Загрузки, Аккаунт/Войти, О приложении, zapret2 (для РФ), Выход.
- **Настройки**: своя инстанция (`http://` или `https://`, без пути; при смене хост-сессии
  сбрасываются), вход/выход в аккаунт soap (`account.php`, cookie сессии подставляется во все
  запросы ядра), «Тихая установка APK через root (su)».
- **Загрузки**: Rust-ядро качает APK (TLS, редиректы, прогресс, отмена), диалог прогресса,
  установка обычная или тихая через root; меню «Загрузки» — список файлов с установкой/удалением.
- **Сайт**: `User-Agent` всегда современный Chrome + `Soap/2.5`; `/` и `/index.html` → `/m.html`;
  `/soft.html` без store → `oddmarket`, `?store=luna` → `oddmarket`; LegacyVK → LarpKate Mobile.
- Внешние ссылки открываются в браузере устройства; кнопка «Назад» — история экранов.

---

## Архитектура

```
Java UI (без WebView): MainActivity, BlockRenderer, ChatScreen, ImageLoader, SoapSettings, SoapDownloads
        │  JNI (libsoap.so)
        ▼
Rust-ядро:
  ui.rs       HTML → блоки (парсер HTML, CSS-классы, спаны, действия)
  jni_ui.rs   JNI нативного UI: nativeLoadUrl / nativeAction / nativeSearch / nativeSoft / nativeChat*
  feeds.rs    погода (Open-Meteo), курсы (cbr-xml-daily.ru), новости (RSS Хабра), геокодинг
  tls.rs      HTTP/1.1 + TLS (rustls), быстрый GET, стриминг
  proxy.rs    локальный HTTP-прокси: /__holo/fetch/…, /__holo/asset/…, ошибки
  download.rs фоновые загрузки APK (редиректы, прогресс, отмена, .part)
  account.rs  вход/регистрация/выход (account.php)
  core.rs     настройки, инстанция, закладки, меню, вкладки
  theme.rs    Holo-тема, шрифты Roboto, логотип, патчи сайта (LarpKate, без LunaStore)
```

- **`src/ui.rs`** — терпимый HTML-парсер, разбор инлайн-стилей, таблица Holo-классов, сборка
  блоков `begin/end/p/tabs/sp/sep` (спаны: текст, `act`, `img`, `in`, `btn`, `chk`).
- **`src/jni_ui.rs`** — нативные страницы: `load_page` (HTML → блоки, гидрирование главной),
  поиск/софт/чат (JSONP API инстанции), действия форм (вход, регистрация, погода).
- **`src/feeds.rs`** — кэш и параллельные запросы внешних данных для главной.
- **`src/tls.rs`** — свой HTTP/1.1-клиент: `send` (только заголовки), `fetch` (в память),
  `stream_body_to` (на диск с прогрессом), `quick_get` (внешние API).

### Почему две реализации TLS-провайдера

| ABI | Rust-цель | Провайдер | Особенности |
|-----|-----------|-----------|-------------|
| `armeabi` | `arm-linux-androideabi` (ARMv5TE) | `rustls-rustcrypto` | `ring` не собирается под ARMv5; счётчики загрузок 32-битные (нет `AtomicU64`) |
| `armeabi-v7a` | `armv7-linux-androideabi` | `ring` | `-march=armv7-a -mthumb -mfpu=vfpv3-d16 -mfloat-abi=softfp` |
| `arm64-v8a` | `aarch64-linux-android` | `ring` | API 21+ |
| `x86` | `i686-linux-android` | `ring` | API 9 stubs |
| `x86_64` | `x86_64-linux-android` | `ring` | API 21+ |

### Совместимость с Android 2.3.3 (API 10)

- Prebuilt `std` ссылается на отсутствующие в bionic API 9 `posix_memalign`, `getauxval` (ARM),
  `dl_iterate_phdr` — реализации в `src/android_compat.rs`; линковка `-Wl,-z,defs`;
  `verify_apk.py` сверяет символы с библиотеками API 9.
- API 9 libs/crt из NDK r10e скопированы в sysroot NDK r27 (`arm-linux-androideabi/9`,
  `i686-linux-android/9`), обёртки — `scripts/toolchains/*.cmd`.
- Java: нет API выше 10 без проверки версии (content:// и `canRequestPackageInstalls` — только
  при новом SDK; `WRITE_EXTERNAL_STORAGE` запрашивается на API 23+; Roboto из ядра на API < 14;
  `Long.compare` не используется и т.п.).
- `classes.dex` — версия 035 (Dalvik 2.3), собран `d8 --min-api 10`.

---

## zapret2 (обход DPI для пользователей в РФ)

В APK встроен **zapret2 v1.0.9** (<https://github.com/bol-van/zapret2>, **GPLv2**):
`assets/zapret2/bin/{armeabi-v7a,arm64-v8a,x86,x86_64}/nfqws2`, `lua/*.lua`, `LICENSE.txt`,
`config.default`. Пункт меню «zapret2 (обход DPI)» — только для региона РФ. Нужны root и NFQUEUE;
в NFQUEUE идёт только трафик приложения (`-m owner --uid-owner <UID>`); для `armeabi` бинарника
нет; бинарники собраны под API 21+ (на Android 2.3 не запустятся); на реальном устройстве не
тестировалось. GPLv2 — исходники по ссылке выше (тег `v1.0.9`).

---

## Сборка

Требования: Rust 1.101 с целями `arm-linux-androideabi`, `armv7-linux-androideabi`,
`aarch64-linux-android`, `i686-linux-android`, `x86_64-linux-android`; Android SDK
(`platforms/android-35`, `build-tools/35.0.0`, `ndk/27.2.12479018` + API 9 libs из NDK r10e в
sysroot); JDK 17; Python 3 (+ Pillow).

```powershell
python scripts\build_apk.py                    # тема → 5 .so → ресурсы → dex → APK → подпись
python scripts\build_apk.py --skip-native --skip-css   # быстрая пересборка Java/ресурсов
python scripts\verify_apk.py                   # проверка APK (ABI, JNI, API 9, WebView отсутствует)
cargo test                                     # тесты ядра (ring)
cargo test --no-default-features --features tls-rustcrypto
cargo run --bin soap-server -- --port 8765     # desktop-ядро для отладки
cargo run --bin soap-server -- --dump /m.html  # JSON-блоки страницы (отладка нативного UI)
```

Промежуточные файлы — в `%TEMP%\opencode\soap-build` и `%TEMP%\opencode\soap-target`
(`aapt2`/`lld` не понимают кириллицу в пути). Отладочный ключ — `android/soap-holo.keystore`
(alias `soapholo`, пароли `android`); для публикации замените.

Установка: `adb install -r dist\Soap-2.5.apk`.

---

## Структура проекта

```
src/            lib.rs, core.rs, proxy.rs, tls.rs, download.rs, account.rs, feeds.rs, theme.rs,
                ui.rs, jni_ui.rs, settings.rs, android_compat.rs, bin/soap-server.rs
assets/holo/    holo.css (генерируется), holo.js
assets/fonts/   Roboto Regular/Medium/Bold/Light + LICENSE (Apache 2.0)
assets/branding/ logo_site.png, logo_at.png, icon.png, larpkate.png
scripts/        build_apk.py, verify_apk.py, build_legacy_css.py, holo-modern.css,
                holo-legacy-fixes.css, make_brand_assets.py, make_icons.py, publish_github.py,
                toolchains/*.cmd
android/        AndroidManifest.xml, res/, java/su/ynd/soap/ (MainActivity, BlockRenderer,
                ChatScreen, ImageLoader, Ui, SoapSettings, SoapDownloads, SoapFileProvider,
                SoapTypefaces, ZapretManager), assets/zapret2/, assets/mitm/README.txt
dist/Soap-2.5.apk
```

---

## Проверено

- `cargo test` — **70+ тестов** (ядро, прокси, TLS-парсер, загрузки, аккаунт, HTML→блоки,
  CSS-классы, формы, шапка/футер сайта отбрасываются, RSS/погода, настройки) в обоих TLS-режимах.
- Desktop-ядро `soap-server --dump`: `/m.html` → 80 блоков (своя строка поиска, свежие курсы ЦБ
  30.12, погода Open-Meteo, новости Хабра, плитка LarpKate Mobile без LegacyVK), `/about.html`,
  `/help.html`, `/chat.html`, `/soft.html`, `/search.html` — парсятся без ошибок.
- `GET /__holo/fetch/<url>`: иконки `soap.ynd.su` и `lime.alwaysdata.net` (OddMarket) отдаются
  как image/png через Rust-TLS.
- Реальная загрузка APK через Rust-ядро (https `lime.alwaysdata.net` и http `api.oldmarket.xyz`)
  — валидные ZIP.
- `scripts/verify_apk.py`: `su.ynd.soap` 2.5 (25), minSdk 10, targetSdk 24, 5 ABI, 28 JNI-функций
  в каждом `libsoap.so`, нет неразрешённых символов вне API 9 (arm/x86), `armeabi` ARMv5TE,
  **WebView в dex отсутствует**, zapret2, Roboto/логотип, подпись v1+v2+v3 — все проверки пройдены.
- Не проверялось: запуск на реальном Android 2.3.3 / 7.0 / эмуляторе, тихая установка через root
  на живом устройстве, вход в реальный аккаунт soap (проверен на тестовом сервере и на реальном
  `account.php` с неверным паролем).

## Лицензии

- Soap — MIT.
- Holo-тема вдохновлена **holo-web** © Zachary Yaro, MIT.
- **zapret2** © bol-van и участники, GPLv2 (`android/assets/zapret2/LICENSE.txt`).
- **Roboto** © Google, Apache License 2.0 (`assets/fonts/LICENSE.txt`).
- Идея TLS-прокси — **Krovatka** (Apache-2.0) и **Wolfius** (GPL-3.0), код не копировался.
